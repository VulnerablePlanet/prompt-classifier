//! Errores y reglas de validación del dominio.

use thiserror::Error;

/// Límite del cuerpo de un prompt (RN-13).
pub const MAX_BODY_BYTES: usize = 32 * 1024;
/// Límite del título de un prompt (RN-13).
pub const MAX_TITLE_CHARS: usize = 200;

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
