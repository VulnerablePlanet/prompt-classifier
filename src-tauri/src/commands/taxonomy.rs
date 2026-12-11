//! Comandos de categorías y tags (RF-03, RF-04).
//
// Mismo falso positivo de clippy 1.98 que `commands/prompt.rs` con
// `#[specta::specta]` en async: no hay `unreachable!()` en los cuerpos.
#![allow(clippy::unreachable)]

use tauri::State;

use crate::dto::{CategoryDto, CreateCategoryInput, TagDto};
use crate::errors::AppError;
use crate::state::AppBootstrap;

/// Crea una categoría. Respeta RN-10 (unicidad entre hermanos).
///
/// # Errors
/// [`AppError`] `validation` (nombre vacío o demasiado largo), `not_found`
/// (padre inexistente) o `conflict` (hermano duplicado).
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn category_create(
    bootstrap: State<'_, AppBootstrap>,
    input: CreateCategoryInput,
) -> Result<CategoryDto, AppError> {
    let state = bootstrap.ready().await?;
    state.categories.create(input).await
}

/// Lista el árbol completo de categorías ordenado por camino.
///
/// # Errors
/// [`AppError`] `storage` si la lectura falla.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn category_list(
    bootstrap: State<'_, AppBootstrap>,
) -> Result<Vec<CategoryDto>, AppError> {
    let state = bootstrap.ready().await?;
    state.categories.list().await
}

/// Lista el vocabulario de tags ordenado por uso (sugerencias, RF-04).
///
/// # Errors
/// [`AppError`] `storage` si la lectura falla.
#[allow(clippy::unreachable)]
#[tauri::command]
#[specta::specta]
pub async fn tag_list(bootstrap: State<'_, AppBootstrap>) -> Result<Vec<TagDto>, AppError> {
    let state = bootstrap.ready().await?;
    state.tags.list().await
}
