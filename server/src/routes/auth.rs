//! Handlers de `/v1/auth/*`.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::Deserialize;

use crate::auth_extractor::AuthUser;
use crate::error::ApiResult;
use crate::extract::ApiJson;
use crate::routes::{enforce_rate, no_store_empty, no_store_json, ClientIp};
use crate::services::auth as service;
use crate::state::AppState;

#[derive(Deserialize)]
pub struct RegisterRequest {
    pub email: String,
    pub password: String,
}

#[derive(Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshRequest {
    pub refresh_token: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogoutRequest {
    pub refresh_token: String,
}

#[derive(Deserialize)]
pub struct TokenRequest {
    pub token: String,
}

#[derive(Deserialize)]
pub struct ForgotRequest {
    pub email: String,
}

#[derive(Deserialize)]
pub struct ResetRequest {
    pub token: String,
    pub password: String,
}

pub async fn register(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    ApiJson(body): ApiJson<RegisterRequest>,
) -> ApiResult<Response> {
    enforce_rate(&state, &ip, "auth", state.config.rate_limit_auth_per_min)?;
    service::register(&state, &body.email, &body.password).await?;
    Ok(no_store_empty(StatusCode::ACCEPTED))
}

pub async fn login(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    ApiJson(body): ApiJson<LoginRequest>,
) -> ApiResult<Response> {
    enforce_rate(&state, &ip, "auth", state.config.rate_limit_auth_per_min)?;
    let user_agent = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|value| value.to_str().ok());
    let session = service::login(&state, &body.email, &body.password, user_agent).await?;
    Ok(no_store_json(session))
}

pub async fn refresh(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    ApiJson(body): ApiJson<RefreshRequest>,
) -> ApiResult<Response> {
    enforce_rate(&state, &ip, "auth", state.config.rate_limit_auth_per_min)?;
    let session = service::refresh(&state, &body.refresh_token).await?;
    Ok(no_store_json(session))
}

pub async fn logout(
    State(state): State<AppState>,
    auth: AuthUser,
    ApiJson(body): ApiJson<LogoutRequest>,
) -> ApiResult<Response> {
    service::logout(&state, &auth, Some(&body.refresh_token)).await?;
    Ok(no_store_empty(StatusCode::NO_CONTENT))
}

pub async fn verify_email(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    ApiJson(body): ApiJson<TokenRequest>,
) -> ApiResult<Response> {
    enforce_rate(&state, &ip, "auth", state.config.rate_limit_auth_per_min)?;
    service::verify_email(&state, &body.token).await?;
    Ok(no_store_empty(StatusCode::NO_CONTENT))
}

pub async fn forgot_password(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    ApiJson(body): ApiJson<ForgotRequest>,
) -> ApiResult<Response> {
    enforce_rate(&state, &ip, "auth", state.config.rate_limit_auth_per_min)?;
    service::forgot_password(&state, &body.email).await?;
    Ok(no_store_empty(StatusCode::ACCEPTED))
}

pub async fn reset_password(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    ApiJson(body): ApiJson<ResetRequest>,
) -> ApiResult<Response> {
    enforce_rate(&state, &ip, "auth", state.config.rate_limit_auth_per_min)?;
    service::reset_password(&state, &body.token, &body.password).await?;
    Ok(no_store_empty(StatusCode::NO_CONTENT))
}
