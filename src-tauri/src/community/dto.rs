//! DTOs del modo Comunidad expuestos por IPC (D-39/D-42/D-43).
//!
//! Solo cruzan a la UI datos públicos y seguros: nunca tokens, refresh
//! tokens, contraseñas, payloads de sincronización ni detalles de transporte.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::dto::IdString;

/// Estado de sesión visible para la UI: solo autenticado sí/no (D-39).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CommunitySessionStatusDto {
    pub authenticated: bool,
}

/// Perfil público del usuario autenticado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UserDto {
    pub id: String,
    pub email: String,
    pub email_verified: bool,
    pub created_at: String,
}

/// Sesión/dispositivo activo del usuario (sin tokens).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SessionDto {
    pub id: String,
    pub created_at: String,
    pub last_used_at: String,
    pub current: bool,
    pub user_agent: Option<String>,
}

/// Entrada de registro.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RegisterInput {
    pub email: String,
    pub password: String,
}

/// Entrada de inicio de sesión.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LoginInput {
    pub email: String,
    pub password: String,
}

/// Entrada de verificación de email.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct VerifyEmailInput {
    pub token: String,
}

/// Entrada de solicitud de recuperación de contraseña.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ForgotPasswordInput {
    pub email: String,
}

/// Entrada de restablecimiento de contraseña.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ResetPasswordInput {
    pub token: String,
    pub password: String,
}

/// Relación de la cuenta con un prompt del catálogo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CommunityViewerDto {
    pub saved: bool,
    pub starred: bool,
    pub is_author: bool,
}

/// Marca de un prompt: guardar es privado; la estrella suma a un contador público.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CommunityMark {
    Save,
    Star,
}

/// Entrada para poner o quitar una marca (idempotente).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SetCommunityMarkInput {
    pub id: String,
    pub mark: CommunityMark,
    pub active: bool,
}

/// Estado de las marcas tras una operación.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CommunityMarksDto {
    pub saved: bool,
    pub starred: bool,
    pub star_count: IdString,
}

/// Lista personal del perfil.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CommunityCollection {
    Published,
    Saved,
    Starred,
}

/// Página solicitada de una lista personal.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CommunityCollectionQuery {
    pub collection: CommunityCollection,
    pub cursor: Option<String>,
}

/// Elemento de una lista personal. `prompt` es `null` si ya no está disponible.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CommunityCollectionItemDto {
    pub id: String,
    pub added_at: String,
    pub status: String,
    pub prompt: Option<CommunityPromptSummaryDto>,
}

/// Página de una lista personal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CommunityCollectionPageDto {
    pub items: Vec<CommunityCollectionItemDto>,
    pub next_cursor: Option<String>,
}

/// Resumen de un prompt comunitario para listados.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CommunityPromptSummaryDto {
    pub id: String,
    pub title: String,
    pub excerpt: String,
    pub author_name: String,
    pub tags: Vec<String>,
    pub license: String,
    pub copy_count: IdString,
    pub star_count: IdString,
    pub published_at: String,
    /// `null` sin sesión iniciada.
    pub viewer: Option<CommunityViewerDto>,
}

/// Prompt comunitario completo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CommunityPromptDto {
    pub id: String,
    pub title: String,
    pub excerpt: String,
    pub author_name: String,
    pub tags: Vec<String>,
    pub license: String,
    pub copy_count: IdString,
    pub star_count: IdString,
    pub published_at: String,
    /// `null` sin sesión iniciada.
    pub viewer: Option<CommunityViewerDto>,
    pub body: String,
    pub category: Option<String>,
    pub status: String,
    pub current_version_number: IdString,
}

/// Página del catálogo comunitario.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CommunityPromptPageDto {
    pub items: Vec<CommunityPromptSummaryDto>,
    pub next_cursor: Option<String>,
}

/// Filtros de listado del catálogo comunitario.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CommunityListQuery {
    pub q: Option<String>,
    pub category: Option<String>,
    pub tag: Option<String>,
    pub sort: Option<String>,
    pub limit: Option<IdString>,
    pub cursor: Option<String>,
}

/// Entrada para publicar un prompt de la biblioteca por su id local.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PublishLocalPromptInput {
    pub prompt_id: IdString,
    pub license: String,
}

/// Entrada para publicar un snapshot local en el catálogo.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PublishCommunityPromptInput {
    pub local_sync_id: String,
    pub version_number: IdString,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub category: Option<String>,
    pub license: String,
}

/// Entrada para editar metadatos públicos de una publicación propia.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCommunityPromptInput {
    pub id: String,
    pub title: Option<String>,
    pub tags: Option<Vec<String>>,
    pub license: Option<String>,
}

/// Entrada para registrar una copia idempotente (204).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CopyCommunityPromptInput {
    pub id: String,
    pub client_event_id: String,
}

/// Entrada para reportar un prompt comunitario.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReportCommunityPromptInput {
    pub community_prompt_id: String,
    pub reason: String,
    pub detail: Option<String>,
}

/// Resultado de crear un reporte.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReportCreatedDto {
    pub id: String,
    pub status: String,
}

/// Exportación de datos de cuenta: JSON serializado como texto para descargar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AccountExportDto {
    pub exported_at: String,
    pub payload_json: String,
}

/// Conflicto de sincronización expuesto a la UI (sin payloads).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncConflictDto {
    pub sync_id: String,
    pub entity_type: String,
    pub reason: String,
    pub op_id: Option<String>,
    pub local_rev: IdString,
    pub remote_rev: IdString,
}

/// Resultado de una sincronización manual (push + pull + apply).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncRunResultDto {
    pub accepted: IdString,
    pub conflicts: Vec<SyncConflictDto>,
    pub applied: IdString,
    pub skipped: IdString,
}

/// Estado local de sincronización expuesto a la UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CommunitySyncStatusDto {
    pub device_id: String,
    pub cursor: Option<String>,
    pub last_sync_at: Option<String>,
    pub last_error: Option<String>,
    pub pending_ops: IdString,
    pub conflicts: IdString,
}
