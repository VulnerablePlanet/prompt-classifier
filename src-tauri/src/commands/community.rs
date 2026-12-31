//! Comandos IPC del modo Comunidad (D-39/D-41/D-42/D-43).
//!
//! Adaptadores delgados: reciben DTOs validados, delegan en los servicios y
//! devuelven solo DTOs públicos seguros. Ningún token, contraseña ni payload
//! de sincronización cruza esta frontera.
//
// clippy 1.98 reporta `clippy::unreachable` en comandos `async` anotados con
// `#[specta::specta]` aunque el cuerpo no contenga `unreachable!()`. Es un
// falso positivo conocido del macro; se silencia acá y no en `lib.rs` para que
// el resto del crate siga prohibiendo la macro.
#![allow(clippy::unreachable)]

use tauri::State;

use crate::community::dto::{
    AccountExportDto, CommunityCollectionPageDto, CommunityCollectionQuery, CommunityListQuery,
    CommunityMarksDto, CommunityPromptDto, CommunityPromptPageDto, CommunitySessionStatusDto,
    CommunitySyncStatusDto, CopyCommunityPromptInput, ForgotPasswordInput, LoginInput,
    PublishCommunityPromptInput, PublishLocalPromptInput, RegisterInput,
    ReportCommunityPromptInput, ReportCreatedDto, ResetPasswordInput, SessionDto,
    SetCommunityMarkInput, SyncRunResultDto, UpdateCommunityPromptInput, UserDto, VerifyEmailInput,
};
use crate::community::library;
use crate::dto::PromptDto;
use crate::errors::AppError;
use crate::state::AppBootstrap;

/// Indica si hay una sesión comunitaria guardada en el almacén seguro.
///
/// # Errors
/// [`AppError`] de almacén seguro o arranque.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_session_status(
    bootstrap: State<'_, AppBootstrap>,
) -> Result<CommunitySessionStatusDto, AppError> {
    let state = bootstrap.ready().await?;
    state.community.session_status().await
}

/// Registra una cuenta validando email y contraseña antes de enviar.
///
/// # Errors
/// [`AppError`] de validación, red o rate limit.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_register(
    bootstrap: State<'_, AppBootstrap>,
    input: RegisterInput,
) -> Result<(), AppError> {
    let state = bootstrap.ready().await?;
    state.community.register(input).await
}

/// Inicia sesión y guarda los tokens solo en el almacén seguro del sistema.
///
/// # Errors
/// [`AppError`] de validación, credenciales, bloqueo, red o almacén seguro.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_login(
    bootstrap: State<'_, AppBootstrap>,
    input: LoginInput,
) -> Result<UserDto, AppError> {
    let state = bootstrap.ready().await?;
    state.community.login(input).await
}

/// Rota la sesión actual (single-flight) usando el refresh token guardado.
///
/// # Errors
/// [`AppError`] `auth.invalid_refresh` o de red/almacén seguro.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_refresh_session(
    bootstrap: State<'_, AppBootstrap>,
) -> Result<CommunitySessionStatusDto, AppError> {
    let state = bootstrap.ready().await?;
    state.community.refresh_session().await
}

/// Cierra la sesión: revoca en el servidor si se puede y limpia los tokens
/// locales sin tocar los datos locales ni el outbox.
///
/// # Errors
/// [`AppError`] de almacén seguro o arranque.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_logout(bootstrap: State<'_, AppBootstrap>) -> Result<(), AppError> {
    let state = bootstrap.ready().await?;
    state.community.logout().await
}

/// Verifica el email con el token opaco recibido.
///
/// # Errors
/// [`AppError`] `auth.invalid_token` o del API.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_verify_email(
    bootstrap: State<'_, AppBootstrap>,
    input: VerifyEmailInput,
) -> Result<(), AppError> {
    let state = bootstrap.ready().await?;
    state.community.verify_email(input).await
}

/// Solicita el correo de recuperación de contraseña.
///
/// # Errors
/// [`AppError`] `validation.email` o del API.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_forgot_password(
    bootstrap: State<'_, AppBootstrap>,
    input: ForgotPasswordInput,
) -> Result<(), AppError> {
    let state = bootstrap.ready().await?;
    state.community.forgot_password(input).await
}

/// Restablece la contraseña con token opaco y nueva contraseña validada.
///
/// # Errors
/// [`AppError`] `auth.invalid_token`, `validation.password` o del API.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_reset_password(
    bootstrap: State<'_, AppBootstrap>,
    input: ResetPasswordInput,
) -> Result<(), AppError> {
    let state = bootstrap.ready().await?;
    state.community.reset_password(input).await
}

/// Devuelve el perfil público del usuario autenticado.
///
/// # Errors
/// [`AppError`] `auth.unauthorized` o de red/API.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_me(bootstrap: State<'_, AppBootstrap>) -> Result<UserDto, AppError> {
    let state = bootstrap.ready().await?;
    state.community.me().await
}

/// Lista las sesiones activas del usuario (sin tokens).
///
/// # Errors
/// [`AppError`] `auth.unauthorized` o de red/API.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_sessions(
    bootstrap: State<'_, AppBootstrap>,
) -> Result<Vec<SessionDto>, AppError> {
    let state = bootstrap.ready().await?;
    state.community.sessions().await
}

/// Exporta los datos de la cuenta como JSON descargable.
///
/// # Errors
/// [`AppError`] `auth.unauthorized` o de red/API.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_export_account(
    bootstrap: State<'_, AppBootstrap>,
) -> Result<AccountExportDto, AppError> {
    let state = bootstrap.ready().await?;
    state.community.export_account().await
}

/// Revoca todas las sesiones activas y limpia los tokens locales.
///
/// # Errors
/// [`AppError`] `auth.unauthorized`, red o almacén seguro.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_revoke_all_sessions(
    bootstrap: State<'_, AppBootstrap>,
) -> Result<(), AppError> {
    let state = bootstrap.ready().await?;
    state.community.revoke_all_sessions().await
}

/// Elimina la cuenta en el servidor y limpia los tokens locales; los datos
/// locales se conservan.
///
/// # Errors
/// [`AppError`] `auth.unauthorized`, red o almacén seguro.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_delete_account(bootstrap: State<'_, AppBootstrap>) -> Result<(), AppError> {
    let state = bootstrap.ready().await?;
    state.community.delete_account().await
}

/// Explora o busca prompts publicados en el catálogo comunitario.
///
/// # Errors
/// [`AppError`] `validation.invalid` en filtros o de red/API.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_list_prompts(
    bootstrap: State<'_, AppBootstrap>,
    query: CommunityListQuery,
) -> Result<CommunityPromptPageDto, AppError> {
    let state = bootstrap.ready().await?;
    state.community.list_prompts(query).await
}

/// Obtiene el detalle público de un prompt comunitario publicado.
///
/// # Errors
/// [`AppError`] `community.not_found` o de red/API.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_get_prompt(
    bootstrap: State<'_, AppBootstrap>,
    id: String,
) -> Result<CommunityPromptDto, AppError> {
    let state = bootstrap.ready().await?;
    state.community.get_prompt(&id).await
}

/// Publica un snapshot local en el catálogo comunitario.
///
/// # Errors
/// [`AppError`] de validación, `community.already_published`,
/// `community.publish_quota`, `auth.email_not_verified` o red.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_publish_prompt(
    bootstrap: State<'_, AppBootstrap>,
    input: PublishCommunityPromptInput,
) -> Result<CommunityPromptDto, AppError> {
    let state = bootstrap.ready().await?;
    state.community.publish_prompt(input).await
}

/// Publica la versión vigente de un prompt de la biblioteca local.
///
/// # Errors
/// [`AppError`] `prompt.not_found`, `prompt.trashed` o los de
/// [`community_publish_prompt`].
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_publish_local(
    bootstrap: State<'_, AppBootstrap>,
    input: PublishLocalPromptInput,
) -> Result<CommunityPromptDto, AppError> {
    let state = bootstrap.ready().await?;
    library::publish_local(&state.community, &state.db, &state.prompt_reader, input).await
}

/// Copia un prompt del catálogo a la biblioteca local, con su atribución.
///
/// # Errors
/// [`AppError`] `community.not_found`, de red, validación o almacenamiento.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_import_prompt(
    bootstrap: State<'_, AppBootstrap>,
    id: String,
) -> Result<PromptDto, AppError> {
    let state = bootstrap.ready().await?;
    library::import_to_library(&state.community, &state.prompt_writer, &id).await
}

/// Pone o quita un guardado o una estrella (idempotente).
///
/// # Errors
/// [`AppError`] `community.not_found`, `auth.unauthorized` o de red.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_set_mark(
    bootstrap: State<'_, AppBootstrap>,
    input: SetCommunityMarkInput,
) -> Result<CommunityMarksDto, AppError> {
    let state = bootstrap.ready().await?;
    state.community.set_mark(input).await
}

/// Lista las publicaciones, los guardados o las estrellas de la cuenta.
///
/// # Errors
/// [`AppError`] `auth.unauthorized`, `validation.invalid` o de red.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_list_collection(
    bootstrap: State<'_, AppBootstrap>,
    query: CommunityCollectionQuery,
) -> Result<CommunityCollectionPageDto, AppError> {
    let state = bootstrap.ready().await?;
    state.community.list_collection(query).await
}

/// Edita título, tags o licencia de una publicación propia.
///
/// # Errors
/// [`AppError`] de validación, `community.forbidden`, `community.not_found` o red.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_update_prompt(
    bootstrap: State<'_, AppBootstrap>,
    input: UpdateCommunityPromptInput,
) -> Result<CommunityPromptDto, AppError> {
    let state = bootstrap.ready().await?;
    state.community.update_prompt(input).await
}

/// Retira una publicación propia del catálogo (idempotente).
///
/// # Errors
/// [`AppError`] `community.forbidden`, `community.not_found` o red.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_delete_prompt(
    bootstrap: State<'_, AppBootstrap>,
    id: String,
) -> Result<(), AppError> {
    let state = bootstrap.ready().await?;
    state.community.delete_prompt(&id).await
}

/// Registra una copia idempotente de un prompt comunitario.
///
/// # Errors
/// [`AppError`] de validación, `community.not_found`, `auth.unauthorized` o red.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_copy_prompt(
    bootstrap: State<'_, AppBootstrap>,
    input: CopyCommunityPromptInput,
) -> Result<(), AppError> {
    let state = bootstrap.ready().await?;
    state.community.copy_prompt(input).await
}

/// Reporta un prompt comunitario para moderación.
///
/// # Errors
/// [`AppError`] de validación, `reports.target_not_found`,
/// `auth.email_not_verified` o red.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_report_prompt(
    bootstrap: State<'_, AppBootstrap>,
    input: ReportCommunityPromptInput,
) -> Result<ReportCreatedDto, AppError> {
    let state = bootstrap.ready().await?;
    state.community.report_prompt(input).await
}

/// Consulta el estado local de sincronización (cursor, pendientes y conflictos).
///
/// # Errors
/// [`AppError`] de almacenamiento o arranque.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_sync_status(
    bootstrap: State<'_, AppBootstrap>,
) -> Result<CommunitySyncStatusDto, AppError> {
    let state = bootstrap.ready().await?;
    state.community_sync.status().await
}

/// Ejecuta una sincronización manual: push del outbox y pull paginado.
///
/// # Errors
/// [`AppError`] de red, sesión, validación o almacenamiento.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn community_sync_now(
    bootstrap: State<'_, AppBootstrap>,
) -> Result<SyncRunResultDto, AppError> {
    let state = bootstrap.ready().await?;
    state.community_sync.sync_now().await
}
