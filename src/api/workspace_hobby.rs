use nrz_api::{
    Activity200Response, ActivityRequestBody, PostV1workspacesBySlugHobbyActivityRequest,
    PostV1workspacesBySlugHobbyActivityRequestPath, PostV1workspacesBySlugHobbyResumeRequest,
    PostV1workspacesBySlugHobbyResumeRequestPath, PostV1workspacesBySlugHobbyResumeResponse,
};

use super::ApiClient;

impl ApiClient {
    pub(crate) async fn record_hobby_activity(
        &self,
        slug: &str,
    ) -> anyhow::Result<Activity200Response> {
        let response = self
            .platform()?
            .post_v1workspaces_by_slug_hobby_activity(PostV1workspacesBySlugHobbyActivityRequest {
                path: PostV1workspacesBySlugHobbyActivityRequestPath {
                    slug: slug.to_owned(),
                },
                body: ActivityRequestBody {},
            })
            .await?;
        api_success!(
            response,
            PostV1workspacesBySlugHobbyActivityRequest,
            PostV1workspacesBySlugHobbyResumeResponse::Ok
        )
    }

    pub(crate) async fn resume_hobby_workspace(
        &self,
        slug: &str,
    ) -> anyhow::Result<Activity200Response> {
        let response = self
            .platform()?
            .post_v1workspaces_by_slug_hobby_resume(PostV1workspacesBySlugHobbyResumeRequest {
                path: PostV1workspacesBySlugHobbyResumeRequestPath {
                    slug: slug.to_owned(),
                },
                body: ActivityRequestBody {},
            })
            .await?;
        api_success!(
            response,
            PostV1workspacesBySlugHobbyResumeRequest,
            PostV1workspacesBySlugHobbyResumeResponse::Ok
        )
    }
}
