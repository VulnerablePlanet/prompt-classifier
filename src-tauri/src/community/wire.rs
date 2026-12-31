//! Contrato HTTP interno con `/v1` y mapeo de errores a [`AppError`] (D-39).
//!
//! Nada de estos tipos cruza la frontera IPC: los tokens solo viven acá y en
//! el almacén seguro. El mapeo usa códigos estables; el cuerpo crudo del
//! servidor nunca se loguea ni se propaga a la UI.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::dto::IdString;
use crate::errors::{AppError, ErrorKind};

use super::dto::{
    CommunityCollectionItemDto, CommunityCollectionPageDto, CommunityMarksDto, CommunityPromptDto,
    CommunityPromptPageDto, CommunityPromptSummaryDto, CommunityViewerDto, ReportCreatedDto,
    SessionDto, UserDto,
};

// ── Envoltorio de error del servidor ────────────────────────────────────────

#[derive(Debug, Clone, Deserialize)]
pub struct ApiErrorEnvelope {
    pub error: ApiErrorBody,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApiErrorBody {
    pub code: String,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub field: Option<String>,
}

fn default_field(code: &'static str) -> Option<String> {
    match code {
        "validation.email" => Some("email".to_string()),
        "validation.password" => Some("password".to_string()),
        "auth.invalid_token" => Some("token".to_string()),
        _ => None,
    }
}

fn default_message(code: &'static str) -> &'static str {
    match code {
        "validation.invalid" => "los datos enviados no son válidos",
        "validation.email" => "el email no tiene un formato válido",
        "validation.password" => "la contraseña no cumple la política de seguridad",
        "auth.invalid_token" => "token inválido, usado o expirado",
        "auth.invalid_credentials" => "email o contraseña incorrectos",
        "auth.invalid_refresh" => "sesión inválida o expirada",
        "auth.unauthorized" => "debes iniciar sesión para continuar",
        "auth.email_not_verified" => "debes verificar tu email antes de continuar",
        "auth.locked" => "demasiados intentos fallidos; inténtalo más tarde",
        "community.not_found" => "prompt comunitario no encontrado",
        "community.forbidden" => "no tienes permiso sobre este prompt comunitario",
        "community.already_published" => "este prompt ya está publicado en la comunidad",
        "community.publish_quota" => "alcanzaste el límite diario de publicaciones",
        "community.secure_storage" => "no se pudo acceder al almacén seguro del sistema",
        "community.unsupported_platform" => {
            "el almacén seguro de tokens no está disponible en esta plataforma"
        }
        "reports.target_not_found" => "el prompt comunitario no existe o ya fue retirado",
        "rate_limited" => "demasiadas solicitudes; inténtalo más tarde",
        "request.too_large" => "la solicitud supera el tamaño máximo permitido",
        "request.unsupported_media_type" => "el formato de la solicitud no es compatible",
        "service.unavailable" => "el servicio no está disponible temporalmente",
        "internal" => "error interno del servicio",
        "network.unreachable" => "no se pudo conectar con el servicio",
        "network.invalid_response" => "el servicio devolvió una respuesta inesperada",
        _ => "ocurrió un error inesperado",
    }
}

fn known_code(raw: &str) -> Option<&'static str> {
    match raw {
        "validation.invalid" => Some("validation.invalid"),
        "validation.email" => Some("validation.email"),
        "validation.password" => Some("validation.password"),
        "auth.invalid_token" => Some("auth.invalid_token"),
        "auth.invalid_credentials" => Some("auth.invalid_credentials"),
        "auth.invalid_refresh" => Some("auth.invalid_refresh"),
        "auth.unauthorized" => Some("auth.unauthorized"),
        "auth.email_not_verified" => Some("auth.email_not_verified"),
        "auth.locked" => Some("auth.locked"),
        "community.not_found" => Some("community.not_found"),
        "community.forbidden" => Some("community.forbidden"),
        "community.already_published" => Some("community.already_published"),
        "community.publish_quota" => Some("community.publish_quota"),
        "community.secure_storage" => Some("community.secure_storage"),
        "community.unsupported_platform" => Some("community.unsupported_platform"),
        "reports.target_not_found" => Some("reports.target_not_found"),
        "rate_limited" => Some("rate_limited"),
        "request.too_large" => Some("request.too_large"),
        "request.unsupported_media_type" => Some("request.unsupported_media_type"),
        "service.unavailable" => Some("service.unavailable"),
        "internal" => Some("internal"),
        _ => None,
    }
}

fn kind_for(code: &'static str) -> ErrorKind {
    match code {
        "validation.invalid"
        | "validation.email"
        | "validation.password"
        | "auth.invalid_token"
        | "request.too_large"
        | "request.unsupported_media_type" => ErrorKind::Validation,
        "auth.invalid_credentials"
        | "auth.invalid_refresh"
        | "auth.unauthorized"
        | "auth.email_not_verified"
        | "community.forbidden" => ErrorKind::Unauthorized,
        "auth.locked" | "rate_limited" | "community.publish_quota" => ErrorKind::RateLimited,
        "community.not_found" | "reports.target_not_found" => ErrorKind::NotFound,
        "community.already_published" => ErrorKind::Conflict,
        "community.secure_storage" => ErrorKind::Storage,
        "service.unavailable" => ErrorKind::Network,
        "community.unsupported_platform" | "internal" => ErrorKind::Fatal,
        _ => ErrorKind::Fatal,
    }
}

/// Construye un [`AppError`] a partir de un código estable y un mensaje.
///
/// # Errors
/// No falla; el tipo de error se deduce del código.
#[must_use]
pub fn error_from_code(
    code: &'static str,
    message: Option<String>,
    field: Option<String>,
    retry_after: Option<i64>,
) -> AppError {
    let base = message
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_else(|| default_message(code).to_string());
    let message = match (kind_for(code), retry_after) {
        (ErrorKind::RateLimited, Some(seconds)) => {
            format!("{base} (reintenta en {seconds} s)")
        }
        _ => base,
    };
    AppError {
        kind: kind_for(code),
        code: code.to_string(),
        message,
        field: field.or_else(|| default_field(code)),
    }
}

/// Construye un error de red local con código estable traducido.
#[must_use]
pub fn network_error(code: &'static str) -> AppError {
    AppError::network(code, default_message(code))
}

/// Mapea una respuesta HTTP no exitosa del API a [`AppError`].
#[must_use]
pub fn map_api_error(
    status: u16,
    body: Option<&ApiErrorEnvelope>,
    fallback_not_found: &'static str,
    retry_after: Option<i64>,
) -> AppError {
    if let Some(code) = body.and_then(|envelope| known_code(&envelope.error.code)) {
        let envelope = body.map(|value| &value.error);
        return error_from_code(
            code,
            envelope.map(|value| value.message.clone()),
            envelope.and_then(|value| value.field.clone()),
            retry_after,
        );
    }

    let fallback = match status {
        400 => "validation.invalid",
        401 => "auth.unauthorized",
        403 => "auth.unauthorized",
        404 => fallback_not_found,
        409 => "community.already_published",
        413 => "request.too_large",
        415 => "request.unsupported_media_type",
        429 => "rate_limited",
        503 => "service.unavailable",
        500..=599 => "internal",
        _ => "internal",
    };
    error_from_code(fallback, None, None, retry_after)
}

// ── Respuestas de auth/cuenta ───────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserResponse {
    pub id: String,
    pub email: String,
    pub email_verified: bool,
    pub created_at: String,
}

impl From<UserResponse> for UserDto {
    fn from(response: UserResponse) -> Self {
        Self {
            id: response.id,
            email: response.email,
            email_verified: response.email_verified,
            created_at: response.created_at,
        }
    }
}

/// Respuesta de login/refresh. Nunca implementa `Debug` para no filtrar tokens.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthSessionResponse {
    pub access_token: String,
    pub refresh_token: String,
    #[serde(rename = "expiresIn")]
    pub _expires_in: i64,
    pub user: UserResponse,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionResponse {
    pub id: String,
    pub created_at: String,
    pub last_used_at: String,
    pub current: bool,
    pub user_agent: Option<String>,
}

impl From<SessionResponse> for SessionDto {
    fn from(response: SessionResponse) -> Self {
        Self {
            id: response.id,
            created_at: response.created_at,
            last_used_at: response.last_used_at,
            current: response.current,
            user_agent: response.user_agent,
        }
    }
}

// ── Peticiones ──────────────────────────────────────────────────────────────

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterRequest {
    pub email: String,
    pub password: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshRequest {
    pub refresh_token: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogoutRequest {
    pub refresh_token: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyEmailRequest {
    pub token: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForgotPasswordRequest {
    pub email: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResetPasswordRequest {
    pub token: String,
    pub password: String,
}

// ── Catálogo comunitario ────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityPromptSummaryResponse {
    pub id: String,
    pub title: String,
    pub excerpt: String,
    pub author_name: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub license: String,
    pub copy_count: i64,
    #[serde(default)]
    pub star_count: i64,
    pub published_at: String,
    #[serde(default)]
    pub viewer: Option<CommunityViewerDto>,
}

impl From<CommunityPromptSummaryResponse> for CommunityPromptSummaryDto {
    fn from(response: CommunityPromptSummaryResponse) -> Self {
        Self {
            id: response.id,
            title: response.title,
            excerpt: response.excerpt,
            author_name: response.author_name,
            tags: response.tags,
            license: response.license,
            copy_count: IdString::from(response.copy_count),
            star_count: IdString::from(response.star_count),
            published_at: response.published_at,
            viewer: response.viewer,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityPromptResponse {
    pub id: String,
    pub title: String,
    pub excerpt: String,
    pub author_name: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub license: String,
    pub copy_count: i64,
    #[serde(default)]
    pub star_count: i64,
    pub published_at: String,
    #[serde(default)]
    pub viewer: Option<CommunityViewerDto>,
    pub body: String,
    pub category: Option<String>,
    pub status: String,
    pub current_version_number: i64,
}

impl From<CommunityPromptResponse> for CommunityPromptDto {
    fn from(response: CommunityPromptResponse) -> Self {
        Self {
            id: response.id,
            title: response.title,
            excerpt: response.excerpt,
            author_name: response.author_name,
            tags: response.tags,
            license: response.license,
            copy_count: IdString::from(response.copy_count),
            star_count: IdString::from(response.star_count),
            published_at: response.published_at,
            viewer: response.viewer,
            body: response.body,
            category: response.category,
            status: response.status,
            current_version_number: IdString::from(response.current_version_number),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityPromptPageResponse {
    pub items: Vec<CommunityPromptSummaryResponse>,
    pub next_cursor: Option<String>,
}

impl From<CommunityPromptPageResponse> for CommunityPromptPageDto {
    fn from(response: CommunityPromptPageResponse) -> Self {
        Self {
            items: response.items.into_iter().map(Into::into).collect(),
            next_cursor: response.next_cursor,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityMarksResponse {
    pub saved: bool,
    pub starred: bool,
    pub star_count: i64,
}

impl From<CommunityMarksResponse> for CommunityMarksDto {
    fn from(response: CommunityMarksResponse) -> Self {
        Self {
            saved: response.saved,
            starred: response.starred,
            star_count: IdString::from(response.star_count),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityCollectionItemResponse {
    pub id: String,
    pub added_at: String,
    pub status: String,
    pub prompt: Option<CommunityPromptSummaryResponse>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityCollectionPageResponse {
    pub items: Vec<CommunityCollectionItemResponse>,
    pub next_cursor: Option<String>,
}

impl From<CommunityCollectionPageResponse> for CommunityCollectionPageDto {
    fn from(response: CommunityCollectionPageResponse) -> Self {
        Self {
            items: response
                .items
                .into_iter()
                .map(|item| CommunityCollectionItemDto {
                    id: item.id,
                    added_at: item.added_at,
                    status: item.status,
                    prompt: item.prompt.map(Into::into),
                })
                .collect(),
            next_cursor: response.next_cursor,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishRequest {
    pub local_sync_id: String,
    pub version_number: i64,
    pub title: String,
    pub body: String,
    pub tags: Vec<String>,
    pub category: Option<String>,
    pub license: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PatchRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyRequest {
    pub client_event_id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportCreatedResponse {
    pub id: String,
    pub status: String,
}

impl From<ReportCreatedResponse> for ReportCreatedDto {
    fn from(response: ReportCreatedResponse) -> Self {
        Self {
            id: response.id,
            status: response.status,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportRequest {
    pub community_prompt_id: String,
    pub reason: String,
    pub detail: Option<String>,
}

// ── Sincronización ──────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncOperationRequest {
    pub op_id: String,
    pub entity_type: String,
    pub sync_id: String,
    pub rev: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<String>,
    pub updated_at: String,
    pub payload: Value,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPushRequest {
    pub device_id: String,
    pub operations: Vec<SyncOperationRequest>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptedOpResponse {
    pub op_id: String,
    pub server_rev: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncConflictResponse {
    pub sync_id: String,
    pub reason: String,
    pub local_rev: i64,
    pub remote_rev: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPushResponse {
    #[serde(default)]
    pub accepted: Vec<AcceptedOpResponse>,
    #[serde(default)]
    pub conflicts: Vec<SyncConflictResponse>,
    #[serde(default)]
    pub cursor: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncChangeResponse {
    pub entity_type: String,
    pub sync_id: String,
    pub server_rev: i64,
    pub deleted_at: Option<String>,
    #[serde(default)]
    pub payload: Value,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPullResponse {
    #[serde(default)]
    pub changes: Vec<SyncChangeResponse>,
    pub cursor: String,
    pub has_more: bool,
}
