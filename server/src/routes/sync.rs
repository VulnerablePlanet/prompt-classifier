//! Handlers de `/v1/sync/*` (requieren email verificado).

use axum::extract::State;
use axum::response::Response;
use serde::Deserialize;

use crate::auth_extractor::VerifiedUser;
use crate::error::ApiResult;
use crate::extract::{ApiJson, ApiQuery};
use crate::routes::no_store_json;
use crate::services::sync as service;
use crate::state::AppState;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPullQuery {
    pub cursor: Option<String>,
    pub limit: Option<i64>,
}

pub async fn push(
    State(state): State<AppState>,
    VerifiedUser(auth): VerifiedUser,
    ApiJson(body): ApiJson<service::SyncPushRequest>,
) -> ApiResult<Response> {
    let response = service::push(&state, &auth.user_id, body).await?;
    Ok(no_store_json(response))
}

pub async fn pull(
    State(state): State<AppState>,
    VerifiedUser(auth): VerifiedUser,
    ApiQuery(query): ApiQuery<SyncPullQuery>,
) -> ApiResult<Response> {
    let response =
        service::pull(&state, &auth.user_id, query.cursor.as_deref(), query.limit).await?;
    Ok(no_store_json(response))
}
