use super::*;

pub(super) async fn cmd_branches_list(
    client: &ApiClient,
    db_id: &str,
    json: bool,
) -> anyhow::Result<()> {
    let list = BranchListResponse {
        data: client
            .database_branches(db_id)
            .await
            .context("failed to list branches")?
            .into_iter()
            .map(Into::into)
            .collect(),
    };

    if json {
        output::json_output(&list);
        return Ok(());
    }

    if list.data.is_empty() {
        eprintln!("  No branches found.");
        return Ok(());
    }

    for b in &list.data {
        let id = output::terminal_line(&b.id);
        let name = output::terminal_line(&b.name);
        let status = output::terminal_line(b.status.as_deref().unwrap_or("unknown"));
        let preview = if b.is_preview_branch == Some(true) {
            " (preview)"
        } else {
            ""
        };
        eprintln!(
            "  {} {}{preview} ({})",
            console::style(id).dim(),
            console::style(name).bold(),
            format_status(&status),
        );
    }
    Ok(())
}

pub(super) async fn cmd_branches_create(
    client: &ApiClient,
    db_id: &str,
    json: bool,
    name: &str,
    idempotency_key: Option<uuid::Uuid>,
) -> anyhow::Result<()> {
    let key = idempotency_key.unwrap_or_else(uuid::Uuid::now_v7);
    output::status(
        json,
        "~",
        format!("Branch attempt: --idempotency-key {key}"),
        output::Phase::Db,
    );
    let response = client
        .create_database_branch(
            db_id,
            nrz_api::BranchRequestBody2 {
                name: name.to_string(),
                ..Default::default()
            },
            key,
        )
        .await
        .context("failed to create branch")?;
    let operation = DatabaseOperation::for_database(response, db_id, OperationType::BranchCreate)?
        .with_key(key);
    print_operation(&operation, json);
    Ok(())
}

pub(super) async fn cmd_branches_delete(
    client: &ApiClient,
    db_id: &str,
    json: bool,
    branch: &str,
) -> anyhow::Result<()> {
    let branch_id = resolve_branch(client, db_id, branch).await?;
    let response = client
        .delete_database_branch(db_id, &branch_id)
        .await
        .context("failed to delete branch")?;
    let operation = DatabaseOperation::for_database(response, db_id, OperationType::BranchDelete)?;
    operation.verify_branch(&branch_id)?;
    print_operation(&operation, json);
    Ok(())
}
