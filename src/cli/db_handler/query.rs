use super::*;
use crate::cli::db::SqlBranch;

pub(super) async fn cmd_connection(
    client: &ApiClient,
    db_id: &str,
    json: bool,
    branch: Option<&str>,
    mode: Option<ConnectionMode>,
    user_id: Option<uuid::Uuid>,
) -> anyhow::Result<()> {
    let selected = fetch_selected_uri(client, db_id, json, branch, mode, user_id).await?;

    if json {
        output::json_output(&selected);
    } else {
        if selected.family_credential == Some(true) {
            eprintln!("{FAMILY_CREDENTIAL_NOTICE}");
        }
        println!("{}", selected.connection_uri);
    }
    Ok(())
}

pub(super) async fn cmd_query(
    client: &ApiClient,
    db_id: &str,
    json: bool,
    sql: String,
    branch: SqlBranch,
) -> anyhow::Result<()> {
    let result = sql::execute(client, db_id, branch, sql)
        .await
        .context("query failed")?;
    if json {
        output::json_output(&result);
        return Ok(());
    }

    if !result.columns.is_empty() && result.row_count > result.rows.len() as i64 {
        eprintln!(
            "  Showing {} of {} rows (Kaiki result limit).",
            result.rows.len(),
            result.row_count
        );
    }
    // Human-readable table output
    if !result.columns.is_empty() {
        eprintln!("  {}", output::terminal_line(&result.columns.join(" | ")));
        eprintln!("  {}", "-".repeat(result.columns.len() * 12));
    }
    for row in &result.rows {
        let vals: Vec<String> = row.iter().map(format_cell).collect();
        eprintln!("  {}", output::terminal_line(&vals.join(" | ")));
    }
    eprintln!();
    eprintln!("  ({} row(s))", result.row_count);
    eprintln!("  Time: {:.1}ms", result.duration_ms);

    Ok(())
}

pub(super) async fn cmd_schema(
    client: &ApiClient,
    db_id: &str,
    json: bool,
    branch: SqlBranch,
) -> anyhow::Result<()> {
    let schema = sql::read_schema(client, db_id, branch).await?;
    if json {
        output::json_output(&schema);
    } else {
        if schema.tables.is_empty() {
            eprintln!("  No tables found in public schema.");
            return Ok(());
        }
        for table in &schema.tables {
            let table_name = output::terminal_line(&table.name);
            eprintln!(
                "  {} {}",
                console::style("TABLE").dim(),
                console::style(table_name).bold()
            );
            for col in &table.columns {
                let nullable = if col.nullable { "NULL" } else { "NOT NULL" };
                let default = col
                    .default
                    .as_ref()
                    .map(|d| format!(" DEFAULT {d}"))
                    .unwrap_or_default();
                let name = output::terminal_line(&col.name);
                let column_type = output::terminal_line(&col.col_type);
                let default = output::terminal_line(&default);
                eprintln!(
                    "    {} {} {}{default}",
                    console::style(name).cyan(),
                    column_type,
                    nullable,
                );
            }
            eprintln!();
        }
    }
    Ok(())
}
