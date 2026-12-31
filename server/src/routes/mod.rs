//! Router HTTP `/v1`: cableado de rutas, cabeceras de seguridad, límite de
//! cuerpo, rate limiting general y logging sin cuerpos ni query strings.

pub mod account;
pub mod auth;
pub mod community;
pub mod reports;
pub mod sync;

use std::convert::Infallible;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, DefaultBodyLimit, FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Serialize;
use serde_json::json;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// IP del cliente: `X-Forwarded-For` solo con `TRUST_PROXY=true`, si no la IP
/// real de la conexión (o `unknown` en tests sin ConnectInfo).
pub struct ClientIp(pub String);

impl FromRequestParts<AppState> for ClientIp {
    type Rejection = Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        Ok(Self(extract_ip(state, &parts.headers, &parts.extensions)))
    }
}

fn extract_ip(
    state: &AppState,
    headers: &HeaderMap,
    extensions: &axum::http::Extensions,
) -> String {
    if state.config.trust_proxy {
        if let Some(value) = headers
            .get("x-forwarded-for")
            .and_then(|raw| raw.to_str().ok())
        {
            if let Some(first) = value.split(',').next() {
                let trimmed = first.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_string();
                }
            }
        }
    }
    extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| addr.ip().to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

/// Aplica el límite por minuto de una categoría para una IP.
pub(crate) fn enforce_rate(
    state: &AppState,
    ip: &str,
    category: &str,
    limit: u32,
) -> ApiResult<()> {
    state
        .limiter
        .check(&format!("{category}:{ip}"), limit, Duration::from_secs(60))
        .map_err(|retry| {
            ApiError::too_many(
                "rate_limited",
                "demasiadas solicitudes; inténtalo más tarde",
                retry,
            )
        })
}

pub(crate) fn no_store_json<T: Serialize>(value: T) -> Response {
    let mut response = Json(value).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

pub(crate) fn no_store_created<T: Serialize>(value: T) -> Response {
    let mut response = (StatusCode::CREATED, Json(value)).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

pub(crate) fn no_store_empty(status: StatusCode) -> Response {
    let mut response = status.into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn general_rate_limit(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let ip = extract_ip(&state, req.headers(), req.extensions());
    match enforce_rate(
        &state,
        &ip,
        "general",
        state.config.rate_limit_general_per_min,
    ) {
        Ok(()) => next.run(req).await,
        Err(error) => error.into_response(),
    }
}

/// Log estructurado de petición: método, ruta (sin query), estado y duración.
async fn request_log(req: Request, next: Next) -> Response {
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let started = Instant::now();
    let response = next.run(req).await;
    tracing::info!(
        method = %method,
        path = %path,
        status = response.status().as_u16(),
        duration_ms = started.elapsed().as_millis(),
        "request"
    );
    response
}

async fn health(State(state): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&state.pool)
        .await
        .map_err(|error| {
            crate::error::log_database_error(&error);
            ApiError::unavailable("service.unavailable", "servicio no disponible")
        })?;
    Ok(Json(json!({ "status": "ok" })))
}

/// Construye el router completo con el estado dado.
pub fn build_router(state: AppState) -> Router {
    let security_headers = [
        ("x-content-type-options", "nosniff"),
        ("x-frame-options", "DENY"),
        ("referrer-policy", "no-referrer"),
        (
            "strict-transport-security",
            "max-age=31536000; includeSubDomains",
        ),
        (
            "content-security-policy",
            "default-src 'none'; frame-ancestors 'none'",
        ),
    ];

    let mut router = Router::new()
        .route("/v1/health", get(health))
        .route("/v1/auth/register", post(auth::register))
        .route("/v1/auth/login", post(auth::login))
        .route("/v1/auth/refresh", post(auth::refresh))
        .route("/v1/auth/logout", post(auth::logout))
        .route("/v1/auth/verify-email", post(auth::verify_email))
        .route("/v1/auth/password/forgot", post(auth::forgot_password))
        .route("/v1/auth/password/reset", post(auth::reset_password))
        .route("/v1/me", get(account::me).delete(account::delete_account))
        .route("/v1/me/export", post(account::export))
        .route(
            "/v1/me/sessions",
            get(account::sessions).delete(account::revoke_sessions),
        )
        .route("/v1/sync/push", post(sync::push))
        .route("/v1/sync/pull", get(sync::pull))
        .route(
            "/v1/community/prompts",
            get(community::list).post(community::publish),
        )
        .route(
            "/v1/community/prompts/{id}",
            get(community::get)
                .patch(community::patch)
                .delete(community::delete_prompt),
        )
        .route("/v1/community/prompts/{id}/copy", post(community::copy))
        .route(
            "/v1/community/prompts/{id}/save",
            put(community::save).delete(community::unsave),
        )
        .route(
            "/v1/community/prompts/{id}/star",
            put(community::star).delete(community::unstar),
        )
        .route("/v1/me/community/published", get(community::my_published))
        .route("/v1/me/community/saved", get(community::my_saved))
        .route("/v1/me/community/starred", get(community::my_starred))
        .route("/v1/reports", post(reports::create));

    for (name, value) in security_headers {
        router = router.layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static(name),
            HeaderValue::from_static(value),
        ));
    }

    router
        .layer(DefaultBodyLimit::max(2 * 1024 * 1024))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            general_rate_limit,
        ))
        .layer(middleware::from_fn(request_log))
        .with_state(state)
}
