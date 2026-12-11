//! Comandos de prompt (CU-01 guardar/editar, CU-03 buscar/listar, detalle, papelera, uso).
//
// clippy 1.98 reporta `clippy::unreachable` en comandos `async` anotados con
// `#[specta::specta]` aunque el cuerpo no contenga `unreachable!()`. Es un
// falso positivo conocido del macro; se silencia acá y no en `lib.rs` para que
// el resto del crate siga prohibiendo la macro.
#![allow(clippy::unreachable)]

use tauri::State;

use crate::dto::{
    CreatePromptInput, IdString, PromptDetailDto, PromptDto, PromptListQuery, RecordUsageInput,
    RestoreVersionInput, SearchQuery, SearchResultDto, UpdatePromptInput,
};
use crate::errors::AppError;
use crate::state::AppBootstrap;

/// Guarda un prompt nuevo: crea su versión 1, la denormalización y el índice
/// FTS en una sola transacción.
///
/// # Errors
/// [`AppError`] con `kind` `validation` (cuerpo vacío o fuera de límite) o
/// `storage` si la transacción no se puede completar.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn prompt_create(
    bootstrap: State<'_, AppBootstrap>,
    input: CreatePromptInput,
) -> Result<PromptDto, AppError> {
    let state = bootstrap.ready().await?;
    let prompt = state.prompt_writer.create(input).await?;
    Ok(PromptDto::from(prompt))
}

/// Búsqueda de texto completo con ranking bm25 y resaltado de coincidencias.
///
/// # Errors
/// [`AppError`] con `kind` `storage` si la consulta falla.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn prompt_search(
    bootstrap: State<'_, AppBootstrap>,
    query: SearchQuery,
) -> Result<SearchResultDto, AppError> {
    let state = bootstrap.ready().await?;
    state.search.search(query).await
}

/// Lista prompts recientes con filtros por categoría, favoritos y papelera.
///
/// # Errors
/// [`AppError`] `validation`, `not_found` o `storage`.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn prompt_list(
    bootstrap: State<'_, AppBootstrap>,
    query: PromptListQuery,
) -> Result<SearchResultDto, AppError> {
    let state = bootstrap.ready().await?;
    state.prompt_reader.list(query).await
}

/// Obtiene el detalle completo de un prompt, su cuerpo actual, tags y versiones.
///
/// # Errors
/// [`AppError`] `validation`, `not_found` o `storage`.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn prompt_get(
    bootstrap: State<'_, AppBootstrap>,
    id: IdString,
) -> Result<PromptDetailDto, AppError> {
    let state = bootstrap.ready().await?;
    state.prompt_reader.get(&id).await
}

/// Edita un prompt activo agregando una nueva versión inmutable.
///
/// # Errors
/// [`AppError`] `validation`, `not_found`, `conflict` o `storage`.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn prompt_update(
    bootstrap: State<'_, AppBootstrap>,
    input: UpdatePromptInput,
) -> Result<PromptDto, AppError> {
    let state = bootstrap.ready().await?;
    let prompt = state.prompt_writer.update(input).await?;
    Ok(PromptDto::from(prompt))
}

/// Restaura una versión histórica creando una nueva versión vigente.
///
/// # Errors
/// [`AppError`] `validation`, `not_found`, `conflict` o `storage`.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn prompt_restore_version(
    bootstrap: State<'_, AppBootstrap>,
    input: RestoreVersionInput,
) -> Result<PromptDto, AppError> {
    let state = bootstrap.ready().await?;
    let prompt = state.prompt_writer.restore_version(input).await?;
    Ok(PromptDto::from(prompt))
}

/// Alterna el marcador de favorito de un prompt.
///
/// # Errors
/// [`AppError`] `validation`, `not_found` o `storage`.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn prompt_toggle_favorite(
    bootstrap: State<'_, AppBootstrap>,
    id: IdString,
) -> Result<PromptDto, AppError> {
    let state = bootstrap.ready().await?;
    let prompt = state.prompt_writer.toggle_favorite(&id).await?;
    Ok(PromptDto::from(prompt))
}

/// Mueve un prompt a la papelera.
///
/// # Errors
/// [`AppError`] `validation`, `not_found` o `storage`.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn prompt_trash(
    bootstrap: State<'_, AppBootstrap>,
    id: IdString,
) -> Result<PromptDto, AppError> {
    let state = bootstrap.ready().await?;
    let prompt = state.prompt_writer.trash(&id).await?;
    Ok(PromptDto::from(prompt))
}

/// Restaura un prompt desde la papelera.
///
/// # Errors
/// [`AppError`] `validation`, `not_found` o `storage`.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn prompt_restore(
    bootstrap: State<'_, AppBootstrap>,
    id: IdString,
) -> Result<PromptDto, AppError> {
    let state = bootstrap.ready().await?;
    let prompt = state.prompt_writer.restore(&id).await?;
    Ok(PromptDto::from(prompt))
}

/// Elimina definitivamente un prompt de la base y del índice FTS.
///
/// # Errors
/// [`AppError`] `validation`, `not_found` o `storage`.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn prompt_delete_permanently(
    bootstrap: State<'_, AppBootstrap>,
    id: IdString,
) -> Result<(), AppError> {
    let state = bootstrap.ready().await?;
    state.prompt_writer.delete_permanently(&id).await
}

/// Registra un uso (copiar/abrir/exportar) de forma idempotente (RN-12).
///
/// # Errors
/// [`AppError`] `validation`, `not_found` o `storage`.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn prompt_record_usage(
    bootstrap: State<'_, AppBootstrap>,
    input: RecordUsageInput,
) -> Result<PromptDto, AppError> {
    let state = bootstrap.ready().await?;
    let prompt = state.prompt_writer.record_usage(input).await?;
    Ok(PromptDto::from(prompt))
}
