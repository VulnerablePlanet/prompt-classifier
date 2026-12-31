//! Handlers de `/v1/community/prompts*`.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::auth_extractor::{AuthUser, OptionalUser, VerifiedUser};
use crate::error::ApiResult;
use crate::extract::{ApiJson, ApiQuery};
use crate::routes::{enforce_rate, no_store_created, no_store_empty, no_store_json, ClientIp};
use crate::services::community as service;
use crate::services::community_marks::{self as marks, Collection, Mark};
use crate::state::AppState;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyRequest {
    pub client_event_id: String,
}

/// El catálogo es público, pero con sesión incluye las marcas de la cuenta: esa
/// variante es personal y no debe quedar en ninguna caché.
fn catalog_json<T: Serialize>(value: T, personal: bool) -> Response {
    if personal {
        no_store_json(value)
    } else {
        Json(value).into_response()
    }
}

pub async fn list(
    State(state): State<AppState>,
    OptionalUser(auth): OptionalUser,
    ApiQuery(query): ApiQuery<service::CommunityListQuery>,
) -> ApiResult<Response> {
    let viewer = auth.as_ref().map(|user| user.user_id.as_str());
    let page = service::list(&state, viewer, query).await?;
    Ok(catalog_json(page, viewer.is_some()))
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
    OptionalUser(auth): OptionalUser,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let viewer = auth.as_ref().map(|user| user.user_id.as_str());
    let prompt = service::get(&state, viewer, &id).await?;
    Ok(catalog_json(prompt, viewer.is_some()))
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

pub async fn save(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let result = marks::set_mark(&state, &auth.user_id, &id, Mark::Save, true).await?;
    Ok(no_store_json(result))
}

pub async fn unsave(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let result = marks::set_mark(&state, &auth.user_id, &id, Mark::Save, false).await?;
    Ok(no_store_json(result))
}

/// La estrella altera un contador público: exige email verificado.
pub async fn star(
    State(state): State<AppState>,
    VerifiedUser(auth): VerifiedUser,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let result = marks::set_mark(&state, &auth.user_id, &id, Mark::Star, true).await?;
    Ok(no_store_json(result))
}

pub async fn unstar(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let result = marks::set_mark(&state, &auth.user_id, &id, Mark::Star, false).await?;
    Ok(no_store_json(result))
}

async fn collection(
    state: &AppState,
    auth: &AuthUser,
    collection: Collection,
    query: marks::CollectionQuery,
) -> ApiResult<Response> {
    let page = marks::list_collection(state, &auth.user_id, collection, query).await?;
    Ok(no_store_json(page))
}

pub async fn my_published(
    State(state): State<AppState>,
    auth: AuthUser,
    ApiQuery(query): ApiQuery<marks::CollectionQuery>,
) -> ApiResult<Response> {
    collection(&state, &auth, Collection::Published, query).await
}

pub async fn my_saved(
    State(state): State<AppState>,
    auth: AuthUser,
    ApiQuery(query): ApiQuery<marks::CollectionQuery>,
) -> ApiResult<Response> {
    collection(&state, &auth, Collection::Saved, query).await
}

pub async fn my_starred(
    State(state): State<AppState>,
    auth: AuthUser,
    ApiQuery(query): ApiQuery<marks::CollectionQuery>,
) -> ApiResult<Response> {
    collection(&state, &auth, Collection::Starred, query).await
}
