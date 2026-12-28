use serde::Serialize;

// ── CLI output types ──────────────────────────────────────

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ManagedDatabase {
    pub(super) id: String,
    pub(super) product_id: Option<String>,
    pub(super) db_name: Option<String>,
    pub(super) status: Option<String>,
    pub(super) cu_size: Option<f64>,
    pub(super) pg_version: Option<i64>,
    pub(super) kaiki_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) operations_available: Option<bool>,
    pub(super) project_attachments: Vec<ProjectAttachment>,
}

pub(super) type ProjectAttachment = nrz_api::Database200ResponseDatumProjectAttachment;

impl ManagedDatabase {
    pub(super) fn belongs_to_project(&self, project_id: &str) -> bool {
        self.product_id.as_deref() == Some(project_id) || self.is_attached_to_project(project_id)
    }

    fn bindings(&self, project_id: &str) -> impl Iterator<Item = &ProjectAttachment> {
        self.project_attachments
            .iter()
            .filter(move |attachment| attachment.project_id.to_string() == project_id)
    }

    pub(super) fn attachment_for_project(&self, project_id: &str) -> Option<&ProjectAttachment> {
        let mut matching = self.bindings(project_id);
        let first = matching.next()?;
        matching.next().is_none().then_some(first)
    }

    pub(super) fn is_attached_to_project(&self, project_id: &str) -> bool {
        self.bindings(project_id).next().is_some()
    }

    pub(super) fn is_injected_for_project(&self, project_id: &str) -> bool {
        self.bindings(project_id)
            .any(|binding| binding.auto_inject_db_url)
    }

    pub(super) fn auto_inject_db_url_for_project(&self, project_id: &str) -> Option<bool> {
        self.attachment_for_project(project_id)
            .map(|attachment| attachment.auto_inject_db_url)
    }

    pub(super) fn env_var_name_for_project(&self, project_id: &str) -> Option<&str> {
        self.attachment_for_project(project_id)
            .map(|attachment| attachment.env_var_name.as_str())
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DatabaseCapabilities {
    pub(super) allowed_cu_sizes: Vec<f64>,
    pub(super) autoscale_max_cu: Option<f64>,
    pub(super) plan: Option<String>,
    pub(super) capabilities_unavailable: bool,
}

#[derive(Debug, Serialize)]
pub(super) struct ListResponse {
    pub(super) next: Option<String>,
    pub(super) data: Vec<ManagedDatabase>,
    #[serde(flatten)]
    pub(super) capabilities: DatabaseCapabilities,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DbInfoResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) main_branch_family_credential: Option<bool>,
    pub(super) permissions: Vec<String>,
    pub(super) main_branch_permissions: Vec<String>,
    #[serde(flatten)]
    pub(super) db: ManagedDatabase,
    #[serde(flatten)]
    pub(super) capabilities: DatabaseCapabilities,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Branch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) family_credential: Option<bool>,
    pub(super) permissions: Vec<String>,
    pub(super) id: String,
    pub(super) name: String,
    pub(super) status: Option<String>,
    pub(super) is_preview_branch: Option<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ConnectionUri {
    pub(super) connection_uri: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) family_credential: Option<bool>,
}

#[derive(Debug, Serialize)]
pub(super) struct BranchListResponse {
    pub(super) data: Vec<Branch>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct QueryResult {
    pub(super) columns: Vec<String>,
    pub(super) rows: Vec<Vec<serde_json::Value>>,
    pub(super) row_count: i64,
    pub(super) duration_ms: i64,
}

// ── Schema introspection types ──────────────────────────────

#[derive(Debug, Serialize)]
pub(super) struct SchemaOutput {
    pub(super) tables: Vec<SchemaTable>,
}

#[derive(Debug, Serialize, serde::Deserialize)]
pub(super) struct SchemaTable {
    pub(super) name: String,
    pub(super) columns: Vec<SchemaColumn>,
}

#[derive(Debug, Serialize, serde::Deserialize)]
pub(super) struct SchemaColumn {
    pub(super) name: String,
    #[serde(rename = "type")]
    pub(super) col_type: String,
    pub(super) nullable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) default: Option<String>,
}
