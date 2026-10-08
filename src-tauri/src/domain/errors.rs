//! Errores y reglas de validación del dominio.

use thiserror::Error;

/// Límite del cuerpo de un prompt (RN-13).
pub const MAX_BODY_BYTES: usize = 32 * 1024;
/// Límite del título de un prompt (RN-13).
pub const MAX_TITLE_CHARS: usize = 200;
/// Límite del nombre visible de tags y categorías (RN-09, RN-10).
pub const MAX_NAME_CHARS: usize = 60;
/// Límite de tags asignables a un prompt (RN-09). Mantiene la lista de ids
/// por debajo de `SQLITE_MAX_VARIABLE_NUMBER` (999 en builds antiguas), de
/// modo que el `UPDATE ... WHERE id IN (...)` de `usage_count` nunca se queda
/// sin parámetros host y revierte el save entero.
pub const MAX_TAGS_PER_PROMPT: usize = 32;

#[derive(Debug, Error)]
pub enum PromptDomainError {
    #[error("el cuerpo del prompt no puede estar vacío")]
    EmptyBody,
    #[error("el cuerpo supera el límite de {limit} bytes")]
    BodyTooLarge { limit: usize },
    #[error("el título supera el límite de {limit} caracteres")]
    TitleTooLong { limit: usize },
}

#[derive(Debug, Error)]
pub enum CategoryDomainError {
    #[error("la categoría {id} no existe")]
    NotFound { id: i64 },
    #[error("la operación crearía un ciclo en el árbol de categorías")]
    Cycle,
    #[error("el nombre no puede estar vacío")]
    EmptyName,
    #[error("el nombre supera el límite de {limit} caracteres")]
    NameTooLong { limit: usize },
}

/// Errores del vocabulario de tags (RN-09).
#[derive(Debug, Error)]
pub enum TagDomainError {
    #[error("el nombre del tag no puede estar vacío")]
    EmptyName,
    #[error("el nombre del tag supera el límite de {limit} caracteres")]
    NameTooLong { limit: usize },
    #[error("un prompt no puede tener más de {limit} tags")]
    TooManyTags { limit: usize },
}

/// RN-13: valida el cuerpo. Función pura del dominio.
///
/// # Errors
/// [`PromptDomainError::EmptyBody`] si está vacío o
/// [`PromptDomainError::BodyTooLarge`] si supera [`MAX_BODY_BYTES`].
pub fn validate_prompt_body(body: &str) -> Result<(), PromptDomainError> {
    if body.trim().is_empty() {
        return Err(PromptDomainError::EmptyBody);
    }
    if body.len() > MAX_BODY_BYTES {
        return Err(PromptDomainError::BodyTooLarge {
            limit: MAX_BODY_BYTES,
        });
    }
    Ok(())
}

/// RN-13: valida el título por cantidad de caracteres (no bytes).
///
/// # Errors
/// [`PromptDomainError::TitleTooLong`] si supera [`MAX_TITLE_CHARS`].
pub fn validate_prompt_title(title: &str) -> Result<(), PromptDomainError> {
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err(PromptDomainError::TitleTooLong {
            limit: MAX_TITLE_CHARS,
        });
    }
    Ok(())
}
