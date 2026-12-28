use super::{ApiClient, QueryResult, SchemaOutput};
use crate::cli::db::SqlBranch;
use anyhow::{Context, ensure};
use nrz_api::QueryRequestBody;

fn request(branch: SqlBranch, sql: String) -> QueryRequestBody {
    let (branch_id, branch_name) = match branch.branch {
        Some(value) => match uuid::Uuid::parse_str(&value) {
            Ok(id) => (Some(id.to_string()), None),
            Err(_) => (None, Some(value)),
        },
        None => (branch.branch_id, None),
    };
    QueryRequestBody {
        sql,
        branch_id,
        branch_name,
        ..Default::default()
    }
}

pub(super) async fn execute(
    client: &ApiClient,
    db_id: &str,
    branch: SqlBranch,
    sql: String,
) -> anyhow::Result<QueryResult> {
    let body = request(branch, sql);
    // Only resume a pre-execution approval. Never replay a SQL script after
    // a timeout, disconnection, provider response or ambiguous command result.
    let response = client
        .approved_step(async |api| api.query_database(db_id, body.clone()).await)
        .await?;
    Ok(QueryResult {
        columns: response.columns,
        row_count: response.row_count,
        rows: response.rows,
        duration_ms: response.duration_ms,
    })
}

// A single snapshot and approval cover both tables and columns. Aggregating
// to one value makes a response size limit observable even for wide schemas.
const PUBLIC_SCHEMA: &str = r#"SELECT COALESCE(jsonb_agg(jsonb_build_object(
            'name', t.table_name, 'columns', t.columns) ORDER BY t.table_name), '[]'::jsonb)::text AS tables
        FROM (
            SELECT t.table_name, COALESCE(jsonb_agg(jsonb_build_object(
                'name', c.column_name, 'type', c.data_type,
                'nullable', c.is_nullable = 'YES', 'default', c.column_default
            ) ORDER BY c.ordinal_position) FILTER (WHERE c.column_name IS NOT NULL), '[]'::jsonb) AS columns
            FROM information_schema.tables AS t
            LEFT JOIN information_schema.columns AS c
                ON c.table_schema = t.table_schema AND c.table_name = t.table_name
            WHERE t.table_schema = 'public'
            GROUP BY t.table_name
        ) AS t"#;

pub(super) async fn read_schema(
    client: &ApiClient,
    db_id: &str,
    branch: SqlBranch,
) -> anyhow::Result<SchemaOutput> {
    let result = execute(client, db_id, branch, PUBLIC_SCHEMA.into())
        .await
        .context("failed to query schema")?;
    ensure!(
        result.columns == ["tables"] && result.row_count == 1,
        "unexpected schema response"
    );
    let [row] = result.rows.as_slice() else {
        anyhow::bail!(
            "Incomplete schema result. Use a narrower query with nrz db query to stay within the Kaiki response limit."
        )
    };
    let [serde_json::Value::String(value)] = row.as_slice() else {
        anyhow::bail!("unexpected schema document")
    };
    Ok(SchemaOutput {
        tables: serde_json::from_str(value).context("invalid schema document")?,
    })
}

#[cfg(test)]
#[path = "sql_tests.rs"]
mod tests;
