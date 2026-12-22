//! Reportes de abuso y ocultación preventiva automática (D-43).

use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;

use crate::error::{ApiError, ApiResult};
use crate::ids::{is_valid_ulid, new_ulid};
use crate::services::audit::{record_audit, record_moderation_action};
use crate::state::AppState;
use crate::time_utils::now_utc;
use crate::validation::MAX_DETAIL_CHARS;

const REASONS: [&str; 6] = [
    "spam",
    "abusive",
    "malware",
    "copyright",
    "personal_data",
    "other",
];

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateReportRequest {
    pub community_prompt_id: String,
    pub reason: String,
    #[serde(default)]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportCreated {
    pub id: String,
    pub status: String,
}

fn target_not_found() -> ApiError {
    ApiError::not_found(
        "reports.target_not_found",
        "el prompt comunitario no existe o ya fue retirado",
    )
}

fn severity_for(reason: &str) -> &'static str {
    match reason {
        "malware" | "copyright" | "personal_data" => "high",
        "abusive" => "medium",
        _ => "low",
    }
}

/// Crea un reporte (idempotente si ya hay uno abierto del mismo usuario) y
/// oculta preventivamente el contenido si es de alta gravedad o alcanza el
/// umbral configurado de reportes abiertos.
///
/// # Errors
/// [`ApiError`] 400 de validación, 404 si el objetivo no existe o interno.
pub async fn create(
    state: &AppState,
    user_id: &str,
    request: CreateReportRequest,
) -> ApiResult<ReportCreated> {
    if !is_valid_ulid(&request.community_prompt_id) {
        return Err(target_not_found());
    }
    let reason = request.reason.trim();
    if !REASONS.contains(&reason) {
        return Err(ApiError::validation(
            "reason",
            "validation.invalid",
            "motivo de reporte no permitido",
        ));
    }
    let detail = match request.detail {
        None => None,
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else if trimmed.chars().count() > MAX_DETAIL_CHARS {
                return Err(ApiError::validation(
                    "detail",
                    "validation.invalid",
                    "el detalle supera los 1000 caracteres",
                ));
            } else {
                Some(trimmed.to_string())
            }
        }
    };
    let severity = severity_for(reason);
    let now = now_utc();
    let mut tx = state.pool.begin().await?;

    let target = sqlx::query(
        "SELECT id, status FROM community_prompts
         WHERE id = $1 AND status IN ('published', 'hidden') FOR UPDATE",
    )
    .bind(&request.community_prompt_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(target) = target else {
        return Err(target_not_found());
    };
    let prompt_status: String = target.try_get("status")?;

    let existing = sqlx::query(
        "SELECT id, status FROM reports
         WHERE community_prompt_id = $1 AND reporter_user_id = $2
           AND status IN ('open', 'reviewing')
         ORDER BY created_at ASC LIMIT 1",
    )
    .bind(&request.community_prompt_id)
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(existing) = existing {
        tx.commit().await?;
        return Ok(ReportCreated {
            id: existing.try_get("id")?,
            status: existing.try_get("status")?,
        });
    }

    let report_id = new_ulid();
    sqlx::query(
        "INSERT INTO reports
            (id, community_prompt_id, reporter_user_id, reason, detail, severity, status, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, 'open', $7)",
    )
    .bind(&report_id)
    .bind(&request.community_prompt_id)
    .bind(user_id)
    .bind(reason)
    .bind(&detail)
    .bind(severity)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    record_audit(
        &mut tx,
        Some(user_id),
        "user",
        "reports.created",
        Some("report"),
        Some(&report_id),
        Some(json!({
            "communityPromptId": request.community_prompt_id,
            "reason": reason,
            "severity": severity,
        })),
    )
    .await?;

    let open_reports: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM reports
         WHERE community_prompt_id = $1 AND status IN ('open', 'reviewing')",
    )
    .bind(&request.community_prompt_id)
    .fetch_one(&mut *tx)
    .await?;

    let hide_reason = if severity == "high" {
        Some("auto_hide:high_severity")
    } else if open_reports >= state.config.auto_hide_report_threshold {
        Some("auto_hide:report_threshold")
    } else {
        None
    };

    if let Some(reason_code) = hide_reason {
        if prompt_status == "published" {
            sqlx::query(
                "UPDATE community_prompts SET status = 'hidden', updated_at = $2 WHERE id = $1",
            )
            .bind(&request.community_prompt_id)
            .bind(now)
            .execute(&mut *tx)
            .await?;
            record_moderation_action(
                &mut tx,
                &request.community_prompt_id,
                None,
                "system",
                "hide",
                Some(reason_code),
            )
            .await?;
            record_audit(
                &mut tx,
                None,
                "system",
                "moderation.hidden",
                Some("community_prompt"),
                Some(&request.community_prompt_id),
                Some(json!({ "reason": reason_code, "openReports": open_reports })),
            )
            .await?;
        }
    }

    tx.commit().await?;
    Ok(ReportCreated {
        id: report_id,
        status: "open".to_string(),
    })
}
