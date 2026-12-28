use super::*;
use uuid::Uuid;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Target<'a> {
    service_id: Uuid,
    service_name: &'a str,
    product_environment_id: Uuid,
    owner_product_environment_id: Uuid,
    environment_name: &'a str,
    provider_branch_id: Uuid,
    branch_name: &'a str,
    main: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    family_credential: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    can_list_users: Option<bool>,
    pooler_available: Option<bool>,
}

// Only the server's branch choices authorize an environment pair. A match by
// workspace environment alone could invent access to another branch.
pub(super) fn binding_targets(
    data: &nrz_api::AttachmentTarget200Response,
    project: Uuid,
) -> Vec<Target<'_>> {
    let main = data
        .database
        .main_branch_id
        .as_deref()
        .and_then(|id| id.parse::<Uuid>().ok());
    let mut targets = Vec::new();
    for branch in data
        .native_branch_choices
        .iter()
        .filter(|branch| branch.can_attach)
    {
        let Some(env) = data.consumer_environments.iter().find(|e| {
            e.product_id == project && e.product_environment_id == branch.product_environment_id
        }) else {
            continue;
        };
        if !data.owner_environments.iter().any(|e| {
            e.product_environment_id == branch.owner_product_environment_id
                && e.workspace_environment_id == env.workspace_environment_id
        }) {
            continue;
        }
        for service in data.services.iter().filter(|s| s.product_id == project) {
            targets.push(Target {
                service_id: service.service_id,
                service_name: &service.service_name,
                product_environment_id: env.product_environment_id,
                owner_product_environment_id: branch.owner_product_environment_id,
                environment_name: &env.name,
                provider_branch_id: branch.id,
                branch_name: &branch.name,
                main: main == Some(branch.id),
                family_credential: branch.family_credential,
                can_list_users: branch.can_list_users,
                pooler_available: branch.pooler_available,
            });
        }
    }
    targets
}

pub(super) async fn cmd_targets(
    client: &ApiClient,
    project: Uuid,
    database: Uuid,
    json: bool,
    workspace: &str,
) -> anyhow::Result<()> {
    let data = client
        .approved_step(async |api| api.database_attachment_targets(database, project).await)
        .await?;
    anyhow::ensure!(
        data.database.id == database,
        "binding targets belong to another database"
    );
    let targets = binding_targets(&data, project);
    if json {
        output::json_output(
            &serde_json::json!({"databaseId":database,"projectId":project,"targets":targets}),
        );
    } else if targets.is_empty() {
        eprintln!(
            "No available binding targets for project {project}. Check the selected project, shared environment and database permissions."
        );
    } else {
        // Only a resolved profile slug is safe to include in a shell command.
        // Explicit tokens have no profile and must never be printed.
        let config = if workspace.is_empty() {
            eprintln!("Use these arguments with `nrz db config` and the same token.");
            format!("{database} --project-id {project}")
        } else {
            anyhow::ensure!(
                workspace
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
                "invalid workspace slug for a command suggestion"
            );
            format!("nrz db config {database} --project-id {project} --workspace={workspace}")
        };
        eprintln!("View current bindings");
        eprintln!("  {config}");
        if targets.iter().any(|t| t.family_credential == Some(true)) {
            eprintln!("{FAMILY_CREDENTIAL_NOTICE}");
        }
        if targets.iter().any(|t| t.can_list_users == Some(true)) {
            eprintln!(
                "For branches marked 'list roles', use nrz db users {database} --branch-id <provider-branch-id> with the same workspace or token. Approval may be required. Add --user-id <role-id> to the binding command for a separate role."
            );
        }
        eprintln!("Create or update a binding");
        for t in targets {
            eprintln!(
                "{} / {} / {}{}{}{}",
                output::terminal_line(t.service_name),
                output::terminal_line(t.environment_name),
                output::terminal_line(t.branch_name),
                if t.main { " (main)" } else { "" },
                if t.family_credential == Some(true) {
                    " (shared primary password)"
                } else {
                    ""
                },
                if t.can_list_users == Some(true) {
                    " (list roles)"
                } else {
                    ""
                }
            );
            eprintln!(
                "  {config} --service-id {} --product-environment-id {} --owner-product-environment-id {} --provider-branch-id {}",
                t.service_id,
                t.product_environment_id,
                t.owner_product_environment_id,
                t.provider_branch_id
            );
        }
        eprintln!(
            "Add --functions-default true for Functions SQL or --auto-inject true for DATABASE_URL."
        );
    }
    Ok(())
}
