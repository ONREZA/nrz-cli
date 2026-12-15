use super::ApiClient;
use anyhow::Context;
use nrz_api::*;

// Native commands share the 200/202 transport while retaining their typed legacy variants.
macro_rules! command_success {
    ($response:expr, $request:ty, $ok:path, $accepted:path, $wrap:path) => {
        match <$request>::parse_response(crate::api::client::ensure_success($response).await?)
            .await
            .map_err(nrz_api::response_error)?
        {
            $ok(value) => Ok(value),
            $accepted(value) => Ok($wrap(value)),
            _ => anyhow::bail!("unexpected successful response from the platform API"),
        }
    };
}

impl ApiClient {
    pub async fn databases(&self) -> anyhow::Result<Database200Response> {
        let response = self
            .platform()?
            .get_v1kaiki_databases(GetV1kaikiDatabasesRequest {
                query: Default::default(),
            })
            .await?;
        api_success!(
            response,
            GetV1kaikiDatabasesRequest,
            GetV1kaikiDatabasesResponse::Ok
        )
    }
    pub async fn create_database(
        &self,
        body: DatabaseRequestBody,
        idempotency_key: uuid::Uuid,
    ) -> anyhow::Result<Database200Response2> {
        let response = self
            .platform()?
            .post_v1kaiki_databases(PostV1kaikiDatabasesRequest {
                body,
                header: PostV1kaikiDatabasesRequestHeader {
                    idempotency_key: Some(idempotency_key.to_string()),
                },
            })
            .await?;
        command_success!(
            response,
            PostV1kaikiDatabasesRequest,
            PostV1kaikiDatabasesResponse::Ok,
            PostV1kaikiDatabasesResponse::Accepted,
            Database200Response2::Object2
        )
    }
    pub async fn database(&self, id: &str) -> anyhow::Result<Database200Response3> {
        let response = self
            .platform()?
            .get_v1kaiki_databases_by_id(GetV1kaikiDatabasesByIdRequest {
                path: GetV1kaikiDatabasesByIdRequestPath {
                    id: id.parse().context("invalid resource ID")?,
                },
            })
            .await?;
        api_success!(
            response,
            GetV1kaikiDatabasesByIdRequest,
            GetV1kaikiDatabasesByIdResponse::Ok
        )
    }
    pub async fn delete_database(&self, id: &str) -> anyhow::Result<Database200Response4> {
        let response = self
            .platform()?
            .delete_v1kaiki_databases_by_id(DeleteV1kaikiDatabasesByIdRequest {
                path: DeleteV1kaikiDatabasesByIdRequestPath {
                    id: id.parse().context("invalid resource ID")?,
                },
            })
            .await?;
        command_success!(
            response,
            DeleteV1kaikiDatabasesByIdRequest,
            DeleteV1kaikiDatabasesByIdResponse::Ok,
            DeleteV1kaikiDatabasesByIdResponse::Accepted,
            Database200Response4::Object
        )
    }
    pub async fn start_database(&self, id: &str) -> anyhow::Result<Start200Response> {
        let response = self
            .platform()?
            .post_v1kaiki_databases_by_id_start(PostV1kaikiDatabasesByIdStartRequest {
                path: PostV1kaikiDatabasesByIdStartRequestPath {
                    id: id.parse().context("invalid resource ID")?,
                },
            })
            .await?;
        command_success!(
            response,
            PostV1kaikiDatabasesByIdStartRequest,
            PostV1kaikiDatabasesByIdStopResponse::Ok,
            PostV1kaikiDatabasesByIdStopResponse::Accepted,
            Start200Response::Object2
        )
    }
    pub async fn stop_database(&self, id: &str) -> anyhow::Result<Start200Response> {
        let response = self
            .platform()?
            .post_v1kaiki_databases_by_id_stop(PostV1kaikiDatabasesByIdStopRequest {
                path: PostV1kaikiDatabasesByIdStopRequestPath {
                    id: id.parse().context("invalid resource ID")?,
                },
            })
            .await?;
        command_success!(
            response,
            PostV1kaikiDatabasesByIdStopRequest,
            PostV1kaikiDatabasesByIdStopResponse::Ok,
            PostV1kaikiDatabasesByIdStopResponse::Accepted,
            Start200Response::Object2
        )
    }
    pub async fn database_operation(
        &self,
        id: &str,
        operation_id: uuid::Uuid,
    ) -> anyhow::Result<Database200Response2ObjectOperation> {
        let response = self
            .platform()?
            .get_v1kaiki_databases_by_id_operations_by_operation_id(
                GetV1kaikiDatabasesByIdOperationsByOperationIdRequest {
                    path: GetV1kaikiDatabasesByIdOperationsByOperationIdRequestPath {
                        id: id.parse().context("invalid resource ID")?,
                        operation_id,
                    },
                },
            )
            .await?;
        api_success!(
            response,
            GetV1kaikiDatabasesByIdOperationsByOperationIdRequest,
            GetV1kaikiDatabasesByIdOperationsByOperationIdResponse::Ok
        )
    }
    pub async fn database_connection(
        &self,
        id: &str,
        direct: bool,
    ) -> anyhow::Result<Connection200Response> {
        let response = self
            .platform()?
            .get_v1kaiki_databases_by_id_connection(GetV1kaikiDatabasesByIdConnectionRequest {
                query: GetV1kaikiDatabasesByIdConnectionRequestQuery {
                    mode: direct.then(|| "direct".to_owned()),
                },
                path: GetV1kaikiDatabasesByIdConnectionRequestPath {
                    id: id.parse().context("invalid resource ID")?,
                },
            })
            .await?;
        api_success!(
            response,
            GetV1kaikiDatabasesByIdConnectionRequest,
            GetV1kaikiDatabasesByIdConnectionResponse::Ok
        )
    }
    pub async fn database_branches(&self, id: &str) -> anyhow::Result<Branch200Response2> {
        let response = self
            .platform()?
            .get_v1kaiki_databases_by_id_branches(GetV1kaikiDatabasesByIdBranchesRequest {
                path: GetV1kaikiDatabasesByIdBranchesRequestPath {
                    id: id.parse().context("invalid resource ID")?,
                },
            })
            .await?;
        api_success!(
            response,
            GetV1kaikiDatabasesByIdBranchesRequest,
            GetV1kaikiDatabasesByIdBranchesResponse::Ok
        )
    }
    pub async fn create_database_branch(
        &self,
        id: &str,
        body: BranchRequestBody2,
        idempotency_key: uuid::Uuid,
    ) -> anyhow::Result<Branch200Response3> {
        let response = self
            .platform()?
            .post_v1kaiki_databases_by_id_branches(PostV1kaikiDatabasesByIdBranchesRequest {
                path: PostV1kaikiDatabasesByIdBranchesRequestPath {
                    id: id.parse().context("invalid resource ID")?,
                },
                body,
                header: PostV1kaikiDatabasesByIdBranchesRequestHeader {
                    idempotency_key: Some(idempotency_key.to_string()),
                },
            })
            .await?;
        command_success!(
            response,
            PostV1kaikiDatabasesByIdBranchesRequest,
            PostV1kaikiDatabasesByIdBranchesResponse::Ok,
            PostV1kaikiDatabasesByIdBranchesResponse::Accepted,
            Branch200Response3::Object2
        )
    }
    pub async fn delete_database_branch(
        &self,
        id: &str,
        branch_id: &str,
    ) -> anyhow::Result<Database200Response4> {
        let response = self
            .platform()?
            .delete_v1kaiki_databases_by_id_branches_by_branch_id(
                DeleteV1kaikiDatabasesByIdBranchesByBranchIdRequest {
                    path: DeleteV1kaikiDatabasesByIdBranchesByBranchIdRequestPath {
                        id: id.parse().context("invalid resource ID")?,
                        branch_id: branch_id.to_string(),
                    },
                },
            )
            .await?;
        command_success!(
            response,
            DeleteV1kaikiDatabasesByIdBranchesByBranchIdRequest,
            DeleteV1kaikiDatabasesByIdResponse::Ok,
            DeleteV1kaikiDatabasesByIdResponse::Accepted,
            Database200Response4::Object
        )
    }
    pub async fn database_branch_connection(
        &self,
        id: &str,
        branch_id: &str,
        direct: bool,
    ) -> anyhow::Result<Connection200Response> {
        let response = self
            .platform()?
            .get_v1kaiki_databases_by_id_branches_by_branch_id_connection(
                GetV1kaikiDatabasesByIdBranchesByBranchIdConnectionRequest {
                    query: GetV1kaikiDatabasesByIdBranchesByBranchIdConnectionRequestQuery {
                        mode: direct.then(|| "direct".to_owned()),
                    },
                    path: GetV1kaikiDatabasesByIdBranchesByBranchIdConnectionRequestPath {
                        id: id.parse().context("invalid resource ID")?,
                        branch_id: branch_id.to_string(),
                    },
                },
            )
            .await?;
        api_success!(
            response,
            GetV1kaikiDatabasesByIdBranchesByBranchIdConnectionRequest,
            GetV1kaikiDatabasesByIdConnectionResponse::Ok
        )
    }
    pub async fn attach_database(
        &self,
        id: &str,
        project_id: &str,
        body: AttachmentRequestBody2,
    ) -> anyhow::Result<Database200ResponseDatumProjectAttachment> {
        let response = self
            .platform()?
            .patch_v1kaiki_databases_by_id_attachments_by_project_id(
                PatchV1kaikiDatabasesByIdAttachmentsByProjectIdRequest {
                    path: PatchV1kaikiDatabasesByIdAttachmentsByProjectIdRequestPath {
                        id: id.parse().context("invalid resource ID")?,
                        project_id: project_id.parse().context("invalid resource ID")?,
                    },
                    body,
                },
            )
            .await?;
        api_success!(
            response,
            PatchV1kaikiDatabasesByIdAttachmentsByProjectIdRequest,
            PatchV1kaikiDatabasesByIdAttachmentsByProjectIdResponse::Ok
        )
    }
}
