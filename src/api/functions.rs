use super::ApiClient;
use anyhow::Context;
use nrz_api::*;

impl ApiClient {
    pub async fn functions(
        &self,
        project_id: &str,
        environment_id: &str,
        service_id: Option<&str>,
    ) -> anyhow::Result<FunctionListResponse> {
        let response = self.platform()?.get_v1projects_by_id_function_activations_environments_by_environment_id_functions(GetV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdFunctionsRequest { path: GetV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdFunctionsRequestPath { id: project_id.parse().context("invalid project ID")?, environment_id: environment_id.parse().context("invalid environment ID")? }, query: GetV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdFunctionsRequestQuery { service_id: service_id.map(str::parse).transpose().context("invalid Service ID")? },}).await?;
        api_success!(
            response,
            GetV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdFunctionsRequest,
            GetV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdFunctionsResponse::Ok
        )
    }
    pub async fn test_invoke_function(
        &self,
        project_id: &str,
        environment_id: &str,
        function_id: &str,
        revision_id: &str,
        body: TestInvokeRequestBody,
    ) -> anyhow::Result<FunctionTestInvokeResponse> {
        let response = self.platform()?.post_v1projects_by_id_function_activations_environments_by_environment_id_functions_by_function_id_revisions_by_revision_id_test_invoke(PostV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdFunctionsByFunctionIdRevisionsByRevisionIdTestInvokeRequest { path: PostV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdFunctionsByFunctionIdRevisionsByRevisionIdTestInvokeRequestPath { id: project_id.parse().context("invalid project ID")?, environment_id: environment_id.parse().context("invalid environment ID")?, function_id: function_id.parse().context("invalid function id")?, revision_id: revision_id.parse().context("invalid revision id")? }, body,}).await?;
        api_success!(response, PostV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdFunctionsByFunctionIdRevisionsByRevisionIdTestInvokeRequest, PostV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdFunctionsByFunctionIdRevisionsByRevisionIdTestInvokeResponse::Ok)
    }
    pub async fn publish_edge_rules(
        &self,
        project_id: uuid::Uuid,
        environment_id: uuid::Uuid,
        body: PublishRequestBody,
    ) -> anyhow::Result<FunctionsPublishResponse> {
        let response = self.platform()?.post_v1projects_by_id_function_activations_environments_by_environment_id_functions_publish(PostV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdFunctionsPublishRequest {
            path: PostV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdFunctionsPublishRequestPath { id: project_id, environment_id },
            body,
        }).await?;
        api_success!(response, PostV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdFunctionsPublishRequest, PostV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdFunctionsPublishResponse::Ok)
    }
    pub async fn active_edge_rules(
        &self,
        project_id: uuid::Uuid,
        environment_id: uuid::Uuid,
        service_id: uuid::Uuid,
    ) -> anyhow::Result<ActiveEdgeRulesResponse> {
        let response = self.platform()?.get_v1projects_by_id_function_activations_environments_by_environment_id_edge_rules(GetV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdEdgeRulesRequest {
            path: GetV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdEdgeRulesRequestPath { id: project_id, environment_id },
            query: GetV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdEdgeRulesRequestQuery { service_id: Some(service_id) },
        }).await?;
        api_success!(
            response,
            GetV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdEdgeRulesRequest,
            GetV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdEdgeRulesResponse::Ok
        )
    }
    pub async fn edge_rules_status(
        &self,
        project_id: uuid::Uuid,
        environment_id: uuid::Uuid,
        service_id: uuid::Uuid,
        body: StatusRequestBody,
    ) -> anyhow::Result<EdgeRulesStatusResponse> {
        let response = self.platform()?.post_v1projects_by_id_function_activations_environments_by_environment_id_edge_rules_status(PostV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdEdgeRulesStatusRequest {
            path: PostV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdEdgeRulesStatusRequestPath { id: project_id, environment_id },
            query: PostV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdEdgeRulesStatusRequestQuery { service_id: Some(service_id) },
            body,
        }).await?;
        api_success!(response, PostV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdEdgeRulesStatusRequest, PostV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdEdgeRulesStatusResponse::Ok)
    }

    pub async fn explain_edge_rules(
        &self,
        project_id: uuid::Uuid,
        environment_id: uuid::Uuid,
        service_id: uuid::Uuid,
        body: ExplainRequestBody2,
    ) -> anyhow::Result<EdgeRulesExplainResponse> {
        let response = self.platform()?.post_v1projects_by_id_function_activations_environments_by_environment_id_edge_rules_explain(PostV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdEdgeRulesExplainRequest {
            path: PostV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdEdgeRulesExplainRequestPath { id: project_id, environment_id },
            query: PostV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdEdgeRulesExplainRequestQuery { service_id: Some(service_id) },
            body,
        }).await?;
        api_success!(response, PostV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdEdgeRulesExplainRequest, PostV1projectsByIdFunctionActivationsEnvironmentsByEnvironmentIdEdgeRulesExplainResponse::Ok)
    }
}
