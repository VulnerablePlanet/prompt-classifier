//! Handler de `/v1/reports`.

use axum::extract::State;
use axum::response::Response;

use crate::auth_extractor::VerifiedUser;
use crate::error::ApiResult;
use crate::extract::ApiJson;
use crate::routes::{enforce_rate, no_store_created, ClientIp};
use crate::services::reports as service;
use crate::state::AppState;

pub async fn create(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    VerifiedUser(auth): VerifiedUser,
    ApiJson(body): ApiJson<service::CreateReportRequest>,
) -> ApiResult<Response> {
    enforce_rate(
        &state,
        &ip,
        "reports",
        state.config.rate_limit_reports_per_min,
    )?;
    let created = service::create(&state, &auth.user_id, body).await?;
    Ok(no_store_created(created))
}
