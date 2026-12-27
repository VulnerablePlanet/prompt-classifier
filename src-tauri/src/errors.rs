//! Errores tipados de la frontera IPC (D-19).
//!
//! El frontend recibe un objeto plano con `kind` + `code`. El `code` es
//! ESTABLE y se trata como API pública: es la clave de i18n y de reintentos.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::domain::errors::{CategoryDomainError, PromptDomainError, TagDomainError};
use crate::repositories::StorageError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum ErrorKind {
    Validation,
    NotFound,
    Conflict,
    Storage,
    Fatal,
    Network,
    Unauthorized,
    RateLimited,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppError {
    pub kind: ErrorKind,
    /// Clave estable, ej. "prompt.body.empty". Nunca se reutiliza con otro significado.
    pub code: String,
    /// Mensaje legible, fallback cuando el frontend no tiene la clave en i18n.
    pub message: String,
    /// Campo implicado cuando aplica, ej. "body".
    pub field: Option<String>,
}

impl AppError {
    #[must_use]
    pub fn validation(
        code: &'static str,
        message: impl Into<String>,
        field: Option<String>,
    ) -> Self {
        Self {
            kind: ErrorKind::Validation,
            code: code.to_string(),
            message: message.into(),
            field,
        }
    }

    #[must_use]
    pub fn not_found(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::NotFound,
            code: code.to_string(),
            message: message.into(),
            field: None,
        }
    }

    #[must_use]
    pub fn conflict(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::Conflict,
            code: code.to_string(),
            message: message.into(),
            field: None,
        }
    }

    #[must_use]
    pub fn storage(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::Storage,
            code: code.to_string(),
            message: message.into(),
            field: None,
        }
    }

    #[must_use]
    pub fn fatal(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::Fatal,
            code: code.to_string(),
            message: message.into(),
            field: None,
        }
    }

    /// Error de transporte o de conectividad con la API (D-39).
    #[must_use]
    pub fn network(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::Network,
            code: code.to_string(),
            message: message.into(),
            field: None,
        }
    }

    /// Sesión ausente, expirada o sin permisos.
    #[must_use]
    pub fn unauthorized(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::Unauthorized,
            code: code.to_string(),
            message: message.into(),
            field: None,
        }
    }

    /// Límite de tasa o cuota alcanzado.
    #[must_use]
    pub fn rate_limited(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::RateLimited,
            code: code.to_string(),
            message: message.into(),
            field: None,
        }
    }
}

impl std::error::Error for AppError {}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "[{}] {}: {}",
            self.kind.to_code(),
            self.code,
            self.message
        )
    }
}

impl ErrorKind {
    fn to_code(self) -> &'static str {
        match self {
            Self::Validation => "validation",
            Self::NotFound => "not_found",
            Self::Conflict => "conflict",
            Self::Storage => "storage",
            Self::Fatal => "fatal",
            Self::Network => "network",
            Self::Unauthorized => "unauthorized",
            Self::RateLimited => "rate_limited",
        }
    }
}

// ── Mapeo de errores de dominio → IPC (tabla de sustitución) ───────────────
impl From<PromptDomainError> for AppError {
    fn from(error: PromptDomainError) -> Self {
        match error {
            PromptDomainError::EmptyBody => Self::validation(
                "prompt.body.empty",
                error.to_string(),
                Some("body".to_string()),
            ),
            PromptDomainError::BodyTooLarge { .. } => Self::validation(
                "prompt.body.too_large",
                error.to_string(),
                Some("body".to_string()),
            ),
            PromptDomainError::TitleTooLong { .. } => Self::validation(
                "prompt.title.too_long",
                error.to_string(),
                Some("title".to_string()),
            ),
        }
    }
}

impl From<CategoryDomainError> for AppError {
    fn from(error: CategoryDomainError) -> Self {
        match error {
            CategoryDomainError::NotFound { .. } => {
                Self::not_found("category.not_found", error.to_string())
            }
            CategoryDomainError::Cycle => Self::conflict("category.cycle", error.to_string()),
            CategoryDomainError::EmptyName => Self::validation(
                "category.name.empty",
                error.to_string(),
                Some("name".to_string()),
            ),
            CategoryDomainError::NameTooLong { .. } => Self::validation(
                "category.name.too_long",
                error.to_string(),
                Some("name".to_string()),
            ),
        }
    }
}

impl From<TagDomainError> for AppError {
    fn from(error: TagDomainError) -> Self {
        match error {
            TagDomainError::EmptyName => Self::validation(
                "tag.name.empty",
                error.to_string(),
                Some("name".to_string()),
            ),
            TagDomainError::NameTooLong { .. } => Self::validation(
                "tag.name.too_long",
                error.to_string(),
                Some("name".to_string()),
            ),
            TagDomainError::TooManyTags { .. } => {
                Self::validation("tag.too_many", error.to_string(), Some("tags".to_string()))
            }
        }
    }
}

impl From<StorageError> for AppError {
    fn from(error: StorageError) -> Self {
        // Los detalles de infra (SQL, nombres de restricciones, rutas) nunca
        // cruzan la frontera IPC: quedan en el log y al frontend le llega un
        // `code` estable con un mensaje genérico.
        tracing::error!(%error, "fallo de almacenamiento");
        Self::storage(
            "storage.error",
            "no se pudo completar la operación de almacenamiento",
        )
    }
}

// La frontera de transacciones (pool.begin/commit) también puede fallar con
// errores crudos de sqlx; se normalizan por el mismo camino que StorageError.
impl From<sqlx::Error> for AppError {
    fn from(error: sqlx::Error) -> Self {
        StorageError::from(error).into()
    }
}

impl From<tauri::Error> for AppError {
    fn from(error: tauri::Error) -> Self {
        Self::fatal("app.tauri", error.to_string())
    }
}

impl From<std::io::Error> for AppError {
    fn from(error: std::io::Error) -> Self {
        // El texto de `io::Error` suele incluir rutas absolutas del usuario.
        tracing::error!(%error, "fallo de entrada/salida");
        Self::storage("storage.io", "no se pudo acceder a los archivos de datos")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_error_no_filtra_el_texto_de_sqlx() {
        let crudo = sqlx::Error::Protocol("fts5: syntax error near \"NOT\"".to_string());
        let error = AppError::from(crudo);
        assert_eq!(error.kind, ErrorKind::Storage);
        assert_eq!(error.code, "storage.error");
        assert!(!error.message.contains("fts5"), "{}", error.message);
    }

    #[test]
    fn io_error_no_filtra_rutas() {
        let crudo = std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "/home/usuario/.local/share/promptvault/promptvault.db",
        );
        let error = AppError::from(crudo);
        assert_eq!(error.code, "storage.io");
        assert!(!error.message.contains("/home"), "{}", error.message);
    }
}
