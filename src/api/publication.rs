use super::ApiClient;
use anyhow::Context;
use nrz_api::*;

/// Only the successful request establishes the remaining lifetime of a grant.
/// The receipt can be a replay of an earlier admission.
#[derive(Debug, Clone, Copy)]
pub(crate) struct AdmissionClock {
    pub sent_at: tokio::time::Instant,
    pub date: Option<chrono::DateTime<chrono::Utc>>,
}

impl ApiClient {
    pub(crate) async fn report_source_transport(
        &self,
        report: serde_json::Value,
    ) -> anyhow::Result<()> {
        let body: TransportRequestBody = serde_json::from_value(report)?;
        self.platform()?
            .post_v1deployments_by_id_static_source_v2transport(
                PostV1deploymentsByIdStaticSourceV2transportRequest {
                    path: PostV1deploymentsByIdStaticSourceV2transportRequestPath {
                        id: body.deployment_id,
                    },
                    body,
                },
            )
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn admit_deployment(
        &self,
        id: &str,
        body: AdmitRequestBody2,
    ) -> anyhow::Result<Admit200Response2> {
        let response = self
            .platform()?
            .post_v1projects_by_id_deployments_admit(PostV1projectsByIdDeploymentsAdmitRequest {
                path: PostV1projectsByIdDeploymentsAdmitRequestPath {
                    id: id.parse().context("invalid resource ID")?,
                },
                body,
            })
            .await?;
        api_success!(
            response,
            PostV1projectsByIdDeploymentsAdmitRequest,
            PostV1projectsByIdDeploymentsAdmitResponse::Ok
        )
    }
    pub async fn create_deployment_set(
        &self,
        body: serde_json::Value,
    ) -> anyhow::Result<serde_json::Value> {
        let response = self
            .platform()?
            .post_v1deployments_set(PostV1deploymentsSetRequest {
                body: serde_json::from_value(body)?,
            })
            .await?;
        let value: anyhow::Result<_> = api_success!(
            response,
            PostV1deploymentsSetRequest,
            PostV1deploymentsSetResponse::Ok
        );
        Ok(serde_json::to_value(value?)?)
    }
    pub async fn admit_deployment_set(
        &self,
        project_id: uuid::Uuid,
        body: serde_json::Value,
    ) -> anyhow::Result<serde_json::Value> {
        let response = self
            .platform()?
            .post_v1projects_by_id_deployments_admit_set(
                PostV1projectsByIdDeploymentsAdmitSetRequest {
                    path: PostV1projectsByIdDeploymentsAdmitSetRequestPath { id: project_id },
                    body: serde_json::from_value(body)?,
                },
            )
            .await?;
        let value: anyhow::Result<_> = api_success!(
            response,
            PostV1projectsByIdDeploymentsAdmitSetRequest,
            PostV1deploymentsSetResponse::Ok
        );
        Ok(serde_json::to_value(value?)?)
    }
    pub async fn runner_context(&self, id: &str) -> anyhow::Result<RunnerContext200Response> {
        let response = self
            .platform()?
            .get_v1deployments_by_id_runner_context(GetV1deploymentsByIdRunnerContextRequest {
                path: GetV1deploymentsByIdRunnerContextRequestPath {
                    id: id.parse().context("invalid resource ID")?,
                },
            })
            .await?;
        api_success!(
            response,
            GetV1deploymentsByIdRunnerContextRequest,
            GetV1deploymentsByIdRunnerContextResponse::Ok
        )
    }
    pub async fn fail_before_source(
        &self,
        id: &str,
        body: FailBeforeSourceRequestBody,
    ) -> anyhow::Result<FailBeforeSource200Response> {
        let response = self
            .platform()?
            .post_v1deployments_by_id_execution_context_fail_before_source(
                PostV1deploymentsByIdExecutionContextFailBeforeSourceRequest {
                    path: PostV1deploymentsByIdExecutionContextFailBeforeSourceRequestPath {
                        id: id.parse().context("invalid resource ID")?,
                    },
                    body,
                },
            )
            .await?;
        api_success!(
            response,
            PostV1deploymentsByIdExecutionContextFailBeforeSourceRequest,
            PostV1deploymentsByIdExecutionContextFailBeforeSourceResponse::Ok
        )
    }
    pub async fn skip_before_source(
        &self,
        id: &str,
        body: SkipBeforeSourceRequestBody,
    ) -> anyhow::Result<FailBeforeSource200Response> {
        let response = self
            .platform()?
            .post_v1deployments_by_id_execution_context_skip_before_source(
                PostV1deploymentsByIdExecutionContextSkipBeforeSourceRequest {
                    path: PostV1deploymentsByIdExecutionContextSkipBeforeSourceRequestPath {
                        id: id.parse().context("invalid resource ID")?,
                    },
                    body,
                },
            )
            .await?;
        api_success!(
            response,
            PostV1deploymentsByIdExecutionContextSkipBeforeSourceRequest,
            PostV1deploymentsByIdExecutionContextFailBeforeSourceResponse::Ok
        )
    }
    pub async fn register_source_v2_metadata(
        &self,
        id: &str,
        body: MetadatumRequestBody,
    ) -> anyhow::Result<Metadatum200Response> {
        let response = self
            .platform()?
            .post_v1deployments_by_id_source_v2metadata(
                PostV1deploymentsByIdSourceV2metadataRequest {
                    path: PostV1deploymentsByIdSourceV2metadataRequestPath {
                        id: id.parse().context("invalid resource ID")?,
                    },
                    body,
                },
            )
            .await?;
        api_success!(
            response,
            PostV1deploymentsByIdSourceV2metadataRequest,
            PostV1deploymentsByIdSourceV2metadataResponse::Ok
        )
    }
    pub async fn admit_static_source_v2(
        &self,
        id: &str,
        body: AdmitRequestBody,
    ) -> anyhow::Result<(Admit200Response, AdmissionClock)> {
        let sent_at = tokio::time::Instant::now();
        let response = self
            .platform()?
            .post_v1deployments_by_id_static_source_v2admit(
                PostV1deploymentsByIdStaticSourceV2admitRequest {
                    path: PostV1deploymentsByIdStaticSourceV2admitRequestPath {
                        id: id.parse().context("invalid resource ID")?,
                    },
                    body,
                },
            )
            .await?;
        let date = super::client::response_date(response.headers());
        let receipt: anyhow::Result<_> = api_success!(
            response,
            PostV1deploymentsByIdStaticSourceV2admitRequest,
            PostV1deploymentsByIdStaticSourceV2admitResponse::Ok
        );
        Ok((receipt?, AdmissionClock { sent_at, date }))
    }
    pub async fn get_compute_config(
        &self,
        project_id: uuid::Uuid,
        service_id: uuid::Uuid,
    ) -> anyhow::Result<ComputeConfig200Response> {
        let response = self
            .platform()?
            .get_v1compute_config_by_project_id(GetV1computeConfigByProjectIdRequest {
                path: GetV1computeConfigByProjectIdRequestPath { project_id },
                query: GetV1computeConfigByProjectIdRequestQuery {
                    service_id: Some(service_id),
                },
            })
            .await?;
        api_success!(
            response,
            GetV1computeConfigByProjectIdRequest,
            GetV1computeConfigByProjectIdResponse::Ok
        )
    }

    pub async fn update_compute_config(
        &self,
        id: &str,
        body: ComputeConfigRequestBody,
    ) -> anyhow::Result<ComputeConfig200Response2> {
        let response = self
            .platform()?
            .put_v1compute_config_by_project_id(PutV1computeConfigByProjectIdRequest {
                path: PutV1computeConfigByProjectIdRequestPath {
                    project_id: id.parse().context("invalid resource ID")?,
                },
                body,
            })
            .await?;
        api_success!(
            response,
            PutV1computeConfigByProjectIdRequest,
            PutV1computeConfigByProjectIdResponse::Ok
        )
    }
}
