use super::*;

fn print_capabilities(capabilities: &DatabaseCapabilities) {
    if let Some(plan) = &capabilities.plan {
        eprintln!("  Plan: {}", output::terminal_line(plan));
    }
    if capabilities.capabilities_unavailable {
        eprintln!("  Compute sizes are currently unavailable.");
    } else {
        let sizes: Vec<_> = capabilities
            .allowed_cu_sizes
            .iter()
            .map(ToString::to_string)
            .collect();
        let sizes = if sizes.is_empty() {
            "none".into()
        } else {
            sizes.join(", ")
        };
        eprintln!("  Allowed CU sizes: {sizes}");
    }
}

pub(super) async fn cmd_list(
    client: &ApiClient,
    project_id: Option<&str>,
    json: bool,
    cursor: Option<String>,
    search: Option<String>,
    limit: u16,
) -> anyhow::Result<()> {
    let mut list: ListResponse = client
        .databases(project_id, cursor, search, limit)
        .await
        .context("failed to list databases")?
        .into();
    if let Some(project_id) = project_id {
        list.data.retain(|db| db.belongs_to_project(project_id));
    }

    if json {
        output::json_output(&list);
        return Ok(());
    }

    if let Some(cursor) = &list.next {
        eprintln!("Next page: --cursor {}", output::terminal_line(cursor));
    }
    print_capabilities(&list.capabilities);
    if list.data.is_empty() {
        eprintln!("  No databases found. Create one with: nrz db create");
        return Ok(());
    }

    eprintln!();

    for db in &list.data {
        let id = output::terminal_line(&db.id);
        let name = output::terminal_line(db.db_name.as_deref().unwrap_or("(unnamed)"));
        let status = output::terminal_line(db.status.as_deref().unwrap_or("unknown"));
        let cu = db.cu_size.map(|v| format!("{v}CU, ")).unwrap_or_default();
        let inject =
            if project_id.and_then(|id| db.auto_inject_db_url_for_project(id)) == Some(true) {
                " [auto-inject]"
            } else {
                ""
            };
        eprintln!(
            "  {} {} ({}{}){inject}",
            console::style(id).dim(),
            console::style(name).bold(),
            cu,
            format_status(&status),
        );
    }
    Ok(())
}

pub(super) async fn cmd_create(
    client: &ApiClient,
    json: bool,
    name: Option<String>,
    cu_size: Option<f64>,
    pg_version: Option<i64>,
    wait: bool,
    idempotency_key: Option<uuid::Uuid>,
) -> anyhow::Result<()> {
    output::status(json, "~", "Creating database...", output::Phase::Db);

    let body = wire::create_body(name, cu_size, pg_version)?;
    const CREATE: &str = "POST /v1/kaiki/databases/";
    anyhow::ensure!(
        client
            .approval_command()
            .is_none_or(|command| command == CREATE),
        "This approval cannot create a database. To follow an accepted creation, use nrz db operation with the operation ID."
    );
    let (creation, key) = client.creation_key(idempotency_key, CREATE)?;
    output::status(
        json,
        "~",
        format!("Creation attempt: --idempotency-key {key}"),
        output::Phase::Db,
    );
    let response = creation
        .approved_step(async |api| api.create_database(body.clone(), key).await)
        .await
        .context("failed to create database")?;
    let mut operation = DatabaseOperation::from(response).with_key(key);
    operation.verify_type(OperationType::DatabaseCreate)?;
    operation.check_outcome()?;
    if wait {
        operation.report_pending_create(json);
        operation = wait_operation(client, operation).await?;
    }
    print_operation(&operation, json);
    Ok(())
}

pub(super) async fn cmd_info(
    client: &ApiClient,
    project_id: Option<&str>,
    db_id: &str,
    json: bool,
) -> anyhow::Result<()> {
    let info: DbInfoResponse = wire::database(client, db_id)
        .await
        .context("failed to get database info")?
        .into();

    if json {
        output::json_output(&info);
        return Ok(());
    }

    let db = &info.db;
    let name = output::terminal_line(db.db_name.as_deref().unwrap_or("(unnamed)"));
    let status = output::terminal_line(db.status.as_deref().unwrap_or("unknown"));
    eprintln!(
        "  {} {}",
        console::style(name).bold(),
        format_status(&status),
    );
    eprintln!("  ID:         {}", output::terminal_line(&db.id));
    if let Some(available) = db.operations_available {
        let status = if available { "available" } else { "restricted" };
        eprintln!("  Operation status: {status}");
    }
    if let Some(cu) = db.cu_size {
        eprintln!("  CU size:    {cu}");
    }
    if let Some(pg) = db.pg_version {
        eprintln!("  PostgreSQL: {pg}");
    }
    if let Some(true) = project_id.and_then(|id| db.auto_inject_db_url_for_project(id)) {
        let var = project_id
            .and_then(|id| db.env_var_name_for_project(id))
            .unwrap_or("DATABASE_URL");
        eprintln!("  Auto-inject: {}", output::terminal_line(var));
    }
    eprintln!(
        "  Database permissions: {}",
        output::terminal_line(&info.permissions.join(", "))
    );
    eprintln!(
        "  Main branch permissions: {}",
        output::terminal_line(&info.main_branch_permissions.join(", "))
    );
    if info.main_branch_family_credential == Some(true) {
        eprintln!("  {FAMILY_CREDENTIAL_NOTICE}");
    }
    print_capabilities(&info.capabilities);
    Ok(())
}

pub(super) async fn cmd_delete(
    client: &ApiClient,
    db_id: &str,
    json: bool,
    force: bool,
) -> anyhow::Result<()> {
    if !force {
        if json || !std::io::stdin().is_terminal() {
            bail!("--force is required to delete database in non-interactive mode");
        }
        eprint!(
            "  {} Delete database {}? [y/N] ",
            console::style("?").yellow().bold(),
            output::terminal_line(db_id)
        );
        std::io::stderr().flush()?;
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)?;
        if !line.trim().eq_ignore_ascii_case("y") {
            eprintln!("  Cancelled.");
            return Ok(());
        }
    }

    let response = client
        .approved_step(async |api| api.delete_database(db_id).await)
        .await
        .context("failed to delete database")?;
    let operation =
        DatabaseOperation::for_database(response, db_id, OperationType::DatabaseDelete)?;
    print_operation(&operation, json);
    Ok(())
}

pub(super) async fn cmd_start_stop(
    client: &ApiClient,
    db_id: &str,
    json: bool,
    action: &str,
) -> anyhow::Result<()> {
    let (response, kind) = match action {
        "start" => (
            client
                .approved_step(async |api| api.start_database(db_id).await)
                .await,
            OperationType::EndpointStart,
        ),
        "stop" => (
            client
                .approved_step(async |api| api.stop_database(db_id).await)
                .await,
            OperationType::EndpointStop,
        ),
        _ => bail!("unsupported database action"),
    };
    let response = response.with_context(|| format!("failed to {action} database"))?;
    let operation = DatabaseOperation::for_database(response, db_id, kind)?;
    print_operation(&operation, json);
    Ok(())
}
