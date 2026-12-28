use super::*;

pub(super) async fn cmd_branches_list(
    client: &ApiClient,
    db_id: &str,
    json: bool,
) -> anyhow::Result<()> {
    let list = BranchListResponse {
        data: client
            .approved_step(async |api| api.database_branches(db_id).await)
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

    if list.data.iter().any(|b| b.family_credential == Some(true)) {
        eprintln!("  {FAMILY_CREDENTIAL_NOTICE}");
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
            "  {} {}{preview} ({}){}",
            console::style(id).dim(),
            console::style(name).bold(),
            format_status(&status),
            if b.family_credential == Some(true) {
                " (shared primary password)"
            } else {
                ""
            },
        );
        eprintln!(
            "    Permissions: {}",
            output::terminal_line(&b.permissions.join(", "))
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
    let database = db_id.parse::<uuid::Uuid>().context("invalid database ID")?;
    let (creation, key) = client.creation_key(
        idempotency_key,
        &format!("POST /v1/kaiki/databases/{database}/branches"),
    )?;
    output::status(
        json,
        "~",
        format!("Branch attempt: --idempotency-key {key}"),
        output::Phase::Db,
    );
    let response = creation
        .approved_step(async |api| {
            api.create_database_branch(
                db_id,
                nrz_api::BranchRequestBody2 {
                    name: name.to_string(),
                    ..Default::default()
                },
                key,
            )
            .await
        })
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
    branch_id: &str,
) -> anyhow::Result<()> {
    let response = client
        .approved_step(async |api| api.delete_database_branch(db_id, branch_id).await)
        .await
        .context("failed to delete branch")?;
    let operation = DatabaseOperation::for_database(response, db_id, OperationType::BranchDelete)?;
    operation.verify_branch(branch_id)?;
    print_operation(&operation, json);
    Ok(())
}

pub(super) async fn cmd_users(
    client: &ApiClient,
    database: uuid::Uuid,
    branch: &str,
    json: bool,
) -> anyhow::Result<()> {
    let mut list = client
        .approved_step(async |api| api.database_users(database, branch).await)
        .await?;
    if json {
        // Keep unknown provider fields, including any secrets, out of the role listing.
        list.additional_properties.clear();
        for user in &mut list.users {
            user.additional_properties.clear();
        }
        output::json_output(&list);
    } else {
        if list.pending == Some(true) {
            eprintln!("Role changes are pending.");
        }
        if list.users.is_empty() {
            eprintln!("No database roles on this branch.");
        }
        for user in list.users {
            let selection = if user.disabled {
                "disabled".to_owned()
            } else if !user.password_available {
                "password unavailable".to_owned()
            } else if user.profile == nrz_api::User200ResponseUserProfile::Primary {
                "--primary-role".to_owned()
            } else {
                format!("--user-id {}", user.id)
            };
            eprintln!(
                "{} · {} · {} · {selection}",
                user.id,
                output::terminal_line(&user.login),
                user.profile
            );
        }
    }
    Ok(())
}
