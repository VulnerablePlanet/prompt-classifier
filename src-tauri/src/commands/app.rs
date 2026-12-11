//! Comandos de estado, recuperación del arranque y respaldo JSON (H-06, H-10).
//
// Mismo falso positivo de clippy 1.98 con `#[specta::specta]` en `async`.
#![allow(clippy::unreachable)]

use tauri::State;

use crate::dto::{AppStatusDto, VaultExportDto, VaultImportSummaryDto};
use crate::errors::AppError;
use crate::state::AppBootstrap;

/// Consulta si la base arrancó correctamente o si requiere recuperación.
///
/// # Errors
/// No suele fallar; mantiene `Result` por uniformidad del contrato IPC.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn app_status(bootstrap: State<'_, AppBootstrap>) -> Result<AppStatusDto, AppError> {
    Ok(bootstrap.status().await)
}

/// Restaura el respaldo automático más reciente tras un fallo de arranque.
///
/// # Errors
/// [`AppError`] `not_found` si no hay respaldo o `storage` si la restauración falla.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn app_restore_backup(
    bootstrap: State<'_, AppBootstrap>,
) -> Result<AppStatusDto, AppError> {
    bootstrap.restore_latest_backup().await
}

/// Exporta la bóveda completa (categorías, prompts, versiones y tags) a JSON.
///
/// # Errors
/// [`AppError`] `storage` si la lectura falla.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn vault_export(bootstrap: State<'_, AppBootstrap>) -> Result<VaultExportDto, AppError> {
    let state = bootstrap.ready().await?;
    state.vault_io.export_vault().await
}

/// Importa un respaldo JSON de forma transaccional e idempotente por `uuid`.
///
/// # Errors
/// [`AppError`] `validation` o `storage` si el respaldo es inválido.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn vault_import(
    bootstrap: State<'_, AppBootstrap>,
    payload: VaultExportDto,
) -> Result<VaultImportSummaryDto, AppError> {
    let state = bootstrap.ready().await?;
    state.vault_io.import_vault(payload).await
}
