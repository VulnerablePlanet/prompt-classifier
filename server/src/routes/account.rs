//! Handlers de `/v1/me*` (perfil, sesiones, exportación y baja).

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;

use crate::auth_extractor::AuthUser;
use crate::error::ApiResult;
use crate::routes::{no_store_empty, no_store_json};
use crate::services::account as service;
use crate::state::AppState;

pub async fn me(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Response> {
    let user = service::get_me(&state, &auth).await?;
    Ok(no_store_json(user))
}

pub async fn export(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Response> {
    let data = service::export_account(&state, &auth).await?;
    Ok(no_store_json(data))
}

pub async fn sessions(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Response> {
    let sessions = service::list_sessions(&state, &auth).await?;
    Ok(no_store_json(sessions))
}

pub async fn revoke_sessions(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Response> {
    service::revoke_all_sessions(&state, &auth).await?;
    Ok(no_store_empty(StatusCode::NO_CONTENT))
}

pub async fn delete_account(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Response> {
    service::delete_account(&state, &auth).await?;
    Ok(no_store_empty(StatusCode::NO_CONTENT))
}
