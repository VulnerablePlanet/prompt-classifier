//! Comandos de prompt (CU-01 guardar, CU-03 buscar).
//
// clippy 1.98 reporta `clippy::unreachable` en comandos `async` anotados con
// `#[specta::specta]` aunque el cuerpo no contenga `unreachable!()`. Es un
// falso positivo conocido del macro; se silencia acá y no en `lib.rs` para que
// el resto del crate siga prohibiendo la macro.
#![allow(clippy::unreachable)]

use tauri::State;

use crate::dto::{CreatePromptInput, PromptDto, SearchQuery, SearchResultDto};
use crate::errors::AppError;
use crate::state::AppState;

/// Guarda un prompt nuevo: crea su versión 1, la denormalización y el índice
/// FTS en una sola transacción.
///
/// # Errors
/// [`AppError`] con `kind` `validation` (cuerpo vacío o fuera de límite) o
/// `storage` si la transacción no se puede completar.
// clippy 1.98 marca `unreachable` en comandos async bajo `#[specta::specta]`;
// no hay ningún `unreachable!()` en el cuerpo: falso positivo conocido.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn prompt_create(
    state: State<'_, AppState>,
    input: CreatePromptInput,
) -> Result<PromptDto, AppError> {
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
    state: State<'_, AppState>,
    query: SearchQuery,
) -> Result<SearchResultDto, AppError> {
    state.search.search(query).await
}
