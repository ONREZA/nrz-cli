use anyhow::{Context, bail};
use nrz_api::{
    GetV1userRequest, GetV1userResponse, GetV1workspacesRequest, GetV1workspacesRequestQuery,
    GetV1workspacesResponse, User200Response2,
};

use super::{ApiClient, StructuredApiError, client::ensure_success};

impl ApiClient {
    pub fn platform(&self) -> anyhow::Result<nrz_api::PlatformClientRaw> {
        Ok(
            nrz_api::PlatformClient::with_client(self.base_url(), self.http_client().clone())?
                .raw(),
        )
    }

    pub async fn user(&self) -> anyhow::Result<User200Response2> {
        let response = self.platform()?.get_v1user(GetV1userRequest {}).await?;
        match GetV1userRequest::parse_response(ensure_success(response).await?)
            .await
            .map_err(nrz_api::response_error)?
        {
            GetV1userResponse::Ok(user) => Ok(user),
            _ => bail!("unexpected successful response from the user API"),
        }
    }

    pub(crate) async fn workspace_for_token(&self) -> anyhow::Result<(String, String)> {
        let response = self
            .platform()?
            .get_v1workspaces(GetV1workspacesRequest {
                query: GetV1workspacesRequestQuery {
                    limit: None,
                    cursor: None,
                },
            })
            .await
            .context("failed to read the workspace for this token")?;
        let response = ensure_success(response).await.map_err(|error| {
            if error.downcast_ref::<StructuredApiError>().is_some_and(|error| {
                error.code == "FORBIDDEN"
                    || (error.code == "NOT_FOUND"
                        && error
                            .details
                            .as_ref()
                            .and_then(|details| details["resourceType"].as_str())
                            == Some("Workspace"))
            }) {
                error.context("workspace for this token is unavailable. Create or join a workspace in the dashboard and use a token issued for it")
            } else {
                error.context("failed to read the workspace for this token")
            }
        })?;
        let GetV1workspacesResponse::Ok(page) = GetV1workspacesRequest::parse_response(response)
            .await
            .map_err(nrz_api::response_error)?
        else {
            bail!("unexpected successful response from the workspace API");
        };
        let [workspace] = &page.workspaces[..] else {
            bail!(
                "expected this token to resolve to one accessible workspace. Check workspace access in the dashboard"
            );
        };
        if page.has_more || page.next_cursor.is_some() || workspace.slug.is_empty() {
            bail!("the workspace response does not identify a single workspace for this token");
        }
        Ok((workspace.slug.clone(), workspace.name.clone()))
    }
}
