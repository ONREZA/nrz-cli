use super::ApiClient;
use nrz_api::{
    PostV1projectsByIdSourceNetworkRequest as Request,
    PostV1projectsByIdSourceNetworkRequestPath as Path,
    PostV1projectsByIdSourceNetworkResponse as Response, SourceNetworkRequestBody, TargetResponse,
};

impl ApiClient {
    pub(crate) async fn source_network(
        &self,
        id: uuid::Uuid,
        cli_endpoint_id: String,
        node: Option<String>,
    ) -> anyhow::Result<TargetResponse> {
        let response = self
            .platform()?
            .post_v1projects_by_id_source_network(Request {
                path: Path { id },
                body: SourceNetworkRequestBody {
                    cli_endpoint_id,
                    node,
                },
            })
            .await?;
        api_success!(response, Request, Response::Ok)
    }
}
