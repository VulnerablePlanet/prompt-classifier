//! Estado compartido de la aplicación (pool, claves, correo y limitador).

use std::sync::Arc;

use sqlx::PgPool;

use crate::config::{Config, ConfigError};
use crate::email::EmailSender;
use crate::rate_limit::RateLimiter;
use crate::security::jwt::{JwtInitError, JwtKeys};
use crate::security::password::{dummy_hash, PasswordError};

#[derive(Debug, thiserror::Error)]
pub enum StateInitError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Jwt(#[from] JwtInitError),
    #[error(transparent)]
    Password(#[from] PasswordError),
}

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub config: Arc<Config>,
    pub jwt: Arc<JwtKeys>,
    pub email: Arc<dyn EmailSender>,
    pub limiter: Arc<RateLimiter>,
    pub dummy_password_hash: Arc<String>,
}

impl AppState {
    /// Construye el estado validando la configuración y preparando claves.
    ///
    /// # Errors
    /// [`StateInitError`] si la configuración, las claves JWT o Argon2 fallan.
    pub async fn new(
        pool: PgPool,
        config: Config,
        email: Arc<dyn EmailSender>,
    ) -> Result<Self, StateInitError> {
        config.validate()?;
        let jwt = JwtKeys::from_config(&config)?;
        let dummy_password_hash = Arc::new(dummy_hash().await?);
        Ok(Self {
            pool,
            config: Arc::new(config),
            jwt,
            email,
            limiter: Arc::new(RateLimiter::new()),
            dummy_password_hash,
        })
    }
}
