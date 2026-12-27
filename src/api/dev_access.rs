use super::ApiClient;
use nrz_api::{
    DevAccessRequestBody, PostV1projectsByIdDevAccessRequest,
    PostV1projectsByIdDevAccessRequestPath, PostV1projectsByIdDevAccessResponse,
};
use uuid::Uuid;

impl ApiClient {
    pub(crate) async fn dev_access(
        &self,
        id: Uuid,
        body: DevAccessRequestBody,
    ) -> anyhow::Result<Option<Uuid>> {
        let response = self
            .platform()?
            .post_v1projects_by_id_dev_access(PostV1projectsByIdDevAccessRequest {
                path: PostV1projectsByIdDevAccessRequestPath { id },
                body,
            })
            .await?;
        let result: anyhow::Result<nrz_api::ProofResponse> = api_success!(
            response,
            PostV1projectsByIdDevAccessRequest,
            PostV1projectsByIdDevAccessResponse::Ok
        );
        Ok(result?.proof)
    }
}

impl ApiClient {
    pub(crate) async fn dev_connect(
        &self,
        id: Uuid,
        body: nrz_api::DevConnectRequestBody,
    ) -> anyhow::Result<nrz_api::DevConnect200Response> {
        use nrz_api::{
            PostV1projectsByIdDevConnectRequest as Request,
            PostV1projectsByIdDevConnectRequestPath as Path,
            PostV1projectsByIdDevConnectResponse as Response,
        };
        let response = self
            .platform()?
            .post_v1projects_by_id_dev_connect(Request {
                path: Path { id },
                body,
            })
            .await?;
        api_success!(response, Request, Response::Ok)
    }
}
