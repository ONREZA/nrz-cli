use super::*;

pub(super) fn create_body(
    name: Option<String>,
    cu_size: Option<f64>,
    pg_version: Option<i64>,
) -> anyhow::Result<nrz_api::DatabaseRequestBody> {
    Ok(nrz_api::DatabaseRequestBody {
        db_name: name,
        pg_version,
        cu_size: cu_size
            .map(|value| {
                serde_json::from_value(serde_json::json!(value))
                    .context("unsupported compute unit size")
            })
            .transpose()?,
        ..Default::default()
    })
}

fn cu(value: nrz_api::Database200ResponseAllowedCuSize) -> f64 {
    use nrz_api::Database200ResponseAllowedCuSize::*;
    match value {
        Value0_25 => 0.25,
        Value0_5 => 0.5,
        Value1 => 1.0,
        Value2 => 2.0,
        Value3 => 3.0,
        Value4 => 4.0,
        Value5 => 5.0,
        Value6 => 6.0,
        Value7 => 7.0,
        Value8 => 8.0,
    }
}

fn database_summary(
    id: uuid::Uuid,
    product_id: Option<uuid::Uuid>,
    db_name: String,
    status: nrz_api::Database200ResponseDatumStatus,
    cu_size: Option<f64>,
    pg_version: i64,
    project_attachments: Vec<ProjectAttachment>,
) -> ManagedDatabase {
    ManagedDatabase {
        id: id.to_string(),
        product_id: product_id.map(|id| id.to_string()),
        db_name: Some(db_name),
        status: Some(status.to_string()),
        cu_size,
        pg_version: Some(pg_version),
        kaiki_status: None,
        operations_available: None,
        project_attachments,
    }
}

impl From<nrz_api::Database200ResponseDatum> for ManagedDatabase {
    fn from(value: nrz_api::Database200ResponseDatum) -> Self {
        let mut db = database_summary(
            value.id,
            value.product_id,
            value.db_name,
            value.status,
            value.cu_size,
            value.pg_version,
            value.project_attachments,
        );
        db.operations_available = value.operations_available;
        db
    }
}

impl From<nrz_api::Database200Response> for ListResponse {
    fn from(value: nrz_api::Database200Response) -> Self {
        Self {
            next: value.next.flatten(),
            data: value.data.into_iter().map(Into::into).collect(),
            capabilities: DatabaseCapabilities {
                allowed_cu_sizes: value.allowed_cu_sizes.into_iter().map(cu).collect(),
                autoscale_max_cu: value.autoscale_max_cu.map(cu),
                plan: value.plan.map(|plan| plan.to_string()),
                capabilities_unavailable: value.capabilities_unavailable,
            },
        }
    }
}

impl From<nrz_api::Database200Response3> for DbInfoResponse {
    fn from(value: nrz_api::Database200Response3) -> Self {
        let mut db = database_summary(
            value.id,
            value.product_id,
            value.db_name,
            value.status,
            value.cu_size,
            value.pg_version,
            value.project_attachments,
        );
        db.operations_available = value.operations_available;
        db.kaiki_status = value.kaiki_status.map(|status| status.to_string());
        Self {
            db,
            permissions: value.permissions,
            main_branch_permissions: value.main_branch_permissions,
            main_branch_family_credential: value.main_branch_family_credential,
            capabilities: DatabaseCapabilities {
                allowed_cu_sizes: value.allowed_cu_sizes.into_iter().map(cu).collect(),
                autoscale_max_cu: value.autoscale_max_cu.map(cu),
                plan: value.plan.map(|plan| plan.to_string()),
                capabilities_unavailable: value.capabilities_unavailable,
            },
        }
    }
}

impl From<nrz_api::ManagedDatabaseBranchListItem> for Branch {
    fn from(value: nrz_api::ManagedDatabaseBranchListItem) -> Self {
        Self {
            id: value.id,
            name: value.name,
            status: Some(value.status.to_string()),
            permissions: value.permissions,
            is_preview_branch: Some(value.is_preview_branch),
            family_credential: value.family_credential,
        }
    }
}

pub(super) async fn database(
    client: &ApiClient,
    id: &str,
) -> anyhow::Result<nrz_api::Database200Response3> {
    let value = client
        .approved_step(async |api| api.database(id).await)
        .await?;
    anyhow::ensure!(
        value.id == id.parse::<uuid::Uuid>()?,
        "database response belongs to another database"
    );
    Ok(value)
}

pub(super) async fn attach(
    client: &ApiClient,
    db_id: &str,
    project_id: &str,
    body: nrz_api::AttachmentRequestBody2,
) -> anyhow::Result<nrz_api::Database200ResponseDatumProjectAttachment> {
    let selected = (
        body.service_id,
        body.product_environment_id,
        body.owner_product_environment_id,
        body.provider_branch_id.clone(),
    );
    let requested = body.use_pooler;
    let role = body.managed_user_id;
    let value = client
        .approved_step(async |api| api.attach_database(db_id, project_id, body.clone()).await)
        .await?;
    anyhow::ensure!(
        value.managed_database_id == db_id.parse::<uuid::Uuid>()?
            && value.project_id == project_id.parse::<uuid::Uuid>()?,
        "attachment response belongs to another database or project"
    );
    anyhow::ensure!(
        (
            value.service_id,
            value.product_environment_id,
            value.owner_product_environment_id,
            value.provider_branch_id.as_str()
        ) == (selected.0, selected.1, selected.2, selected.3.as_str()),
        "attachment response belongs to another Service, ProductEnvironment or provider branch"
    );
    anyhow::ensure!(
        requested.is_none() || requested == value.use_pooler,
        "server did not confirm the requested database connection mode"
    );
    anyhow::ensure!(
        role == value.managed_user_id,
        "server did not confirm the requested database role"
    );
    Ok(value)
}
