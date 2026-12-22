//! Handlers de `/v1/community/prompts*`.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::Json;
use serde::Deserialize;

use crate::auth_extractor::{AuthUser, VerifiedUser};
use crate::error::ApiResult;
use crate::extract::{ApiJson, ApiQuery};
use crate::routes::{enforce_rate, no_store_created, no_store_empty, no_store_json, ClientIp};
use crate::services::community as service;
use crate::state::AppState;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyRequest {
    pub client_event_id: String,
}

pub async fn list(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<service::CommunityListQuery>,
) -> ApiResult<Json<service::CommunityPromptPage>> {
    let page = service::list(&state, query).await?;
    Ok(Json(page))
}

pub async fn publish(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    VerifiedUser(auth): VerifiedUser,
    ApiJson(body): ApiJson<service::PublishPromptRequest>,
) -> ApiResult<Response> {
    enforce_rate(
        &state,
        &ip,
        "publish",
        state.config.rate_limit_publish_per_min,
    )?;
    let created = service::publish(&state, &auth.user_id, body).await?;
    Ok(no_store_created(created))
}

pub async fn get(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<service::CommunityPrompt>> {
    let prompt = service::get(&state, &id).await?;
    Ok(Json(prompt))
}

pub async fn patch(
    State(state): State<AppState>,
    VerifiedUser(auth): VerifiedUser,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<service::CommunityPromptPatch>,
) -> ApiResult<Response> {
    let updated = service::patch(&state, &auth.user_id, &id, body).await?;
    Ok(no_store_json(updated))
}

pub async fn delete_prompt(
    State(state): State<AppState>,
    VerifiedUser(auth): VerifiedUser,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    service::delete(&state, &auth.user_id, &id).await?;
    Ok(no_store_empty(StatusCode::NO_CONTENT))
}

pub async fn copy(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<CopyRequest>,
) -> ApiResult<Response> {
    service::copy(&state, &auth.user_id, &id, &body.client_event_id).await?;
    Ok(no_store_empty(StatusCode::NO_CONTENT))
}
