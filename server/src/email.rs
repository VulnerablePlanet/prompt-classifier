//! Envío de correo transaccional.
//!
//! El proveedor definitivo (SMTP/API) está pendiente de decisión (D-40/D-44).
//! El adaptador de desarrollo escribe los correos en un directorio local
//! (`EMAIL_OUTBOX_DIR`) para poder verificar cuentas sin exponer tokens en
//! logs. En producción `Config::validate` exige un backend configurado.

use std::path::PathBuf;

use async_trait::async_trait;
use serde::Serialize;

use crate::ids::new_ulid;
use crate::time_utils::{format_ts, now_utc};

#[derive(Debug, thiserror::Error)]
pub enum EmailError {
    #[error("backend de correo no configurado")]
    NotConfigured,
    #[error("no se pudo escribir el correo en el outbox: {0}")]
    Io(#[from] std::io::Error),
    #[error("no se pudo serializar el correo: {0}")]
    Serialize(#[from] serde_json::Error),
}

/// Envío de verificaciones y restablecimientos. Nunca debe registrar el token.
#[async_trait]
pub trait EmailSender: Send + Sync {
    async fn send_verification(&self, to: &str, token: &str) -> Result<(), EmailError>;
    async fn send_password_reset(&self, to: &str, token: &str) -> Result<(), EmailError>;
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OutboxMessage<'a> {
    kind: &'a str,
    to: &'a str,
    token: &'a str,
    created_at: String,
}

/// Backend de desarrollo: un archivo JSON por correo en `dir`.
pub struct OutboxEmailSender {
    dir: PathBuf,
}

impl OutboxEmailSender {
    #[must_use]
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    async fn write_message(&self, kind: &str, to: &str, token: &str) -> Result<(), EmailError> {
        let kind = kind.to_string();
        let to = to.to_string();
        let token = token.to_string();
        let dir = self.dir.clone();
        tokio::task::spawn_blocking(move || -> Result<(), EmailError> {
            std::fs::create_dir_all(&dir)?;
            let message = OutboxMessage {
                kind: &kind,
                to: &to,
                token: &token,
                created_at: format_ts(now_utc()),
            };
            let contents = serde_json::to_vec_pretty(&message)?;
            let path = dir.join(format!("{}-{}.json", kind, new_ulid()));
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            let mut file = options.open(path)?;
            std::io::Write::write_all(&mut file, &contents)?;
            Ok(())
        })
        .await
        .map_err(|_| EmailError::NotConfigured)?
    }
}

#[async_trait]
impl EmailSender for OutboxEmailSender {
    async fn send_verification(&self, to: &str, token: &str) -> Result<(), EmailError> {
        self.write_message("verification", to, token).await
    }

    async fn send_password_reset(&self, to: &str, token: &str) -> Result<(), EmailError> {
        self.write_message("password-reset", to, token).await
    }
}

/// Backend deshabilitado (solo desarrollo): falla de forma explícita.
pub struct DisabledEmailSender;

#[async_trait]
impl EmailSender for DisabledEmailSender {
    async fn send_verification(&self, _to: &str, _token: &str) -> Result<(), EmailError> {
        Err(EmailError::NotConfigured)
    }

    async fn send_password_reset(&self, _to: &str, _token: &str) -> Result<(), EmailError> {
        Err(EmailError::NotConfigured)
    }
}
