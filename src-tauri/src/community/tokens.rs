//! Almacén seguro de tokens de sesión (D-39/D-41).
//!
//! Los tokens viven exclusivamente en el almacén del sistema operativo
//! (`keyring` v1 en escritorio) y nunca cruzan la frontera IPC ni se escriben
//! en logs. Android/iOS devuelven un error estable de plataforma no soportada.

use std::fmt;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::errors::AppError;

/// Par de tokens de una sesión. `Debug` redactado a propósito: este tipo no
/// debe poder filtrarse por un log accidental.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TokenBundle {
    pub(crate) access_token: String,
    pub(crate) refresh_token: String,
}

impl fmt::Debug for TokenBundle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenBundle")
            .field("access_token", &"<redacted>")
            .field("refresh_token", &"<redacted>")
            .finish()
    }
}

/// Puerto del almacén de tokens. Inyectable para pruebas sin tocar el llavero
/// real del sistema operativo.
#[async_trait]
pub trait TokenStore: Send + Sync {
    /// Lee la sesión guardada; `None` si no hay ninguna.
    ///
    /// # Errors
    /// [`AppError`] de almacenamiento o plataforma si el almacén falla.
    async fn load(&self) -> Result<Option<TokenBundle>, AppError>;

    /// Guarda la sesión reemplazando la anterior.
    ///
    /// # Errors
    /// [`AppError`] de almacenamiento o plataforma si el almacén falla.
    async fn save(&self, bundle: &TokenBundle) -> Result<(), AppError>;

    /// Borra la sesión guardada; idempotente.
    ///
    /// # Errors
    /// [`AppError`] de almacenamiento o plataforma si el almacén falla.
    async fn clear(&self) -> Result<(), AppError>;
}

fn secure_storage_error() -> AppError {
    AppError::storage(
        "community.secure_storage",
        "no se pudo acceder al almacén seguro del sistema",
    )
}

impl KeyringTokenStore {
    pub const DEFAULT_SERVICE: &'static str = "com.promptvault.community";
    pub const DEFAULT_ACCOUNT: &'static str = "session";
}

/// Almacén de tokens de escritorio sobre el llavero nativo (`keyring` v1).
#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[derive(Debug, Clone)]
pub struct KeyringTokenStore {
    service: String,
    account: String,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl KeyringTokenStore {
    #[must_use]
    pub fn new(service: impl Into<String>, account: impl Into<String>) -> Self {
        Self {
            service: service.into(),
            account: account.into(),
        }
    }

    async fn run_blocking<T, F>(&self, operation: F) -> Result<T, AppError>
    where
        T: Send + 'static,
        F: FnOnce(&str, &str) -> Result<T, AppError> + Send + 'static,
    {
        let service = self.service.clone();
        let account = self.account.clone();
        tokio::task::spawn_blocking(move || operation(&service, &account))
            .await
            .map_err(|_| secure_storage_error())?
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[async_trait]
impl TokenStore for KeyringTokenStore {
    async fn load(&self) -> Result<Option<TokenBundle>, AppError> {
        self.run_blocking(|service, account| {
            let entry =
                keyring::Entry::new(service, account).map_err(|_| secure_storage_error())?;
            match entry.get_password() {
                Ok(raw) => {
                    let bundle: TokenBundle =
                        serde_json::from_str(&raw).map_err(|_| secure_storage_error())?;
                    Ok(Some(bundle))
                }
                Err(keyring::Error::NoEntry) => Ok(None),
                Err(_) => {
                    tracing::error!("fallo al leer el almacén seguro del sistema");
                    Err(secure_storage_error())
                }
            }
        })
        .await
    }

    async fn save(&self, bundle: &TokenBundle) -> Result<(), AppError> {
        let encoded = serde_json::to_string(bundle).map_err(|_| secure_storage_error())?;
        self.run_blocking(move |service, account| {
            let entry =
                keyring::Entry::new(service, account).map_err(|_| secure_storage_error())?;
            entry
                .set_password(&encoded)
                .map_err(|_| secure_storage_error())
        })
        .await
    }

    async fn clear(&self) -> Result<(), AppError> {
        self.run_blocking(|service, account| {
            let entry =
                keyring::Entry::new(service, account).map_err(|_| secure_storage_error())?;
            match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(_) => {
                    tracing::error!("fallo al limpiar el almacén seguro del sistema");
                    Err(secure_storage_error())
                }
            }
        })
        .await
    }
}

/// Plataformas móviles sin integración de llavero en esta fase: error estable
/// `community.unsupported_platform` en vez de un fallback inseguro.
#[cfg(any(target_os = "android", target_os = "ios"))]
#[derive(Debug, Default, Clone, Copy)]
pub struct KeyringTokenStore;

#[cfg(any(target_os = "android", target_os = "ios"))]
impl KeyringTokenStore {
    #[must_use]
    pub fn new(_service: impl Into<String>, _account: impl Into<String>) -> Self {
        Self
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
#[async_trait]
impl TokenStore for KeyringTokenStore {
    async fn load(&self) -> Result<Option<TokenBundle>, AppError> {
        Err(AppError::fatal(
            "community.unsupported_platform",
            "el almacén seguro de tokens no está disponible en esta plataforma",
        ))
    }

    async fn save(&self, _bundle: &TokenBundle) -> Result<(), AppError> {
        Err(AppError::fatal(
            "community.unsupported_platform",
            "el almacén seguro de tokens no está disponible en esta plataforma",
        ))
    }

    async fn clear(&self) -> Result<(), AppError> {
        Err(AppError::fatal(
            "community.unsupported_platform",
            "el almacén seguro de tokens no está disponible en esta plataforma",
        ))
    }
}

/// Almacén en memoria para pruebas y para inyección en servicios.
#[derive(Debug, Clone, Default)]
pub struct MemoryTokenStore {
    inner: std::sync::Arc<tokio::sync::Mutex<Option<TokenBundle>>>,
}

impl MemoryTokenStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Inspecciona la sesión guardada (solo tests).
    ///
    /// # Errors
    /// No falla: el mutex en memoria no se envenena.
    pub async fn peek(&self) -> Option<TokenBundle> {
        self.inner.lock().await.clone()
    }
}

#[async_trait]
impl TokenStore for MemoryTokenStore {
    async fn load(&self) -> Result<Option<TokenBundle>, AppError> {
        Ok(self.inner.lock().await.clone())
    }

    async fn save(&self, bundle: &TokenBundle) -> Result<(), AppError> {
        *self.inner.lock().await = Some(bundle.clone());
        Ok(())
    }

    async fn clear(&self) -> Result<(), AppError> {
        *self.inner.lock().await = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bundle() -> TokenBundle {
        TokenBundle {
            access_token: "access-secreto".to_string(),
            refresh_token: "refresh-secreto".to_string(),
        }
    }

    #[tokio::test]
    async fn el_almacen_en_memoria_guarda_lee_y_limpia() -> Result<(), Box<dyn std::error::Error>> {
        let store = MemoryTokenStore::new();
        assert!(store.load().await?.is_none());

        let session = bundle();
        store.save(&session).await?;
        assert_eq!(store.load().await?, Some(session));
        assert_eq!(store.peek().await, Some(bundle()));

        store.clear().await?;
        assert!(store.load().await?.is_none());
        store.clear().await?;
        Ok(())
    }

    #[test]
    fn debug_de_tokens_redacta_los_secretos() {
        let bundle = bundle();
        let rendered = format!("{bundle:?}");
        assert!(!rendered.contains("access-secreto"));
        assert!(!rendered.contains("refresh-secreto"));
        assert!(rendered.contains("redacted"));
    }
}
