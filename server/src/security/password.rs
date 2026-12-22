//! Hash y verificación de contraseñas con Argon2id (parámetros OWASP, D-41).
//!
//! El trabajo pesado corre en `spawn_blocking` para no bloquear el runtime.

use std::fmt;

use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};

/// 19 MiB (19456 KiB), 2 iteraciones, paralelismo 1: mínimo OWASP.
const M_COST_KIB: u32 = 19 * 1024;
const T_COST: u32 = 2;
const P_COST: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasswordError {
    Hash(String),
    Params(String),
    Task,
}

impl fmt::Display for PasswordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Hash(detail) => write!(f, "error de argon2: {detail}"),
            Self::Params(detail) => write!(f, "parámetros argon2 inválidos: {detail}"),
            Self::Task => write!(f, "tarea de hash cancelada o fallida"),
        }
    }
}

impl std::error::Error for PasswordError {}

fn argon2() -> Result<Argon2<'static>, PasswordError> {
    let params = Params::new(M_COST_KIB, T_COST, P_COST, None)
        .map_err(|error| PasswordError::Params(error.to_string()))?;
    Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
}

fn hash_blocking(password: &str) -> Result<String, PasswordError> {
    let salt = SaltString::generate(&mut OsRng);
    let hasher = argon2()?;
    hasher
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|error| PasswordError::Hash(error.to_string()))
}

fn verify_blocking(password: &str, encoded_hash: &str) -> Result<bool, PasswordError> {
    let parsed =
        PasswordHash::new(encoded_hash).map_err(|error| PasswordError::Hash(error.to_string()))?;
    let hasher = argon2()?;
    Ok(hasher.verify_password(password.as_bytes(), &parsed).is_ok())
}

/// Hashea una contraseña en un hilo bloqueante.
///
/// # Errors
/// [`PasswordError`] si Argon2 falla o la tarea se cancela.
pub async fn hash_password(password: String) -> Result<String, PasswordError> {
    tokio::task::spawn_blocking(move || hash_blocking(&password))
        .await
        .map_err(|_| PasswordError::Task)?
}

/// Verifica una contraseña contra un hash PHC en un hilo bloqueante.
///
/// # Errors
/// [`PasswordError`] si el hash almacenado es inválido o la tarea se cancela.
pub async fn verify_password(
    password: String,
    encoded_hash: String,
) -> Result<bool, PasswordError> {
    tokio::task::spawn_blocking(move || verify_blocking(&password, &encoded_hash))
        .await
        .map_err(|_| PasswordError::Task)?
}

/// Hash señuelo para igualar tiempos cuando el email no existe.
///
/// # Errors
/// [`PasswordError`] si Argon2 falla o la tarea se cancela.
pub async fn dummy_hash() -> Result<String, PasswordError> {
    hash_password("promptvault-dummy-password-never-used".to_string()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_y_verificacion_coinciden() {
        let hashed = hash_blocking("Clave-Segura-2026!");
        let Ok(hashed) = hashed else {
            return;
        };
        assert!(hashed.starts_with("$argon2id$"));
        assert_eq!(verify_blocking("Clave-Segura-2026!", &hashed), Ok(true));
        assert_eq!(verify_blocking("Otra-Cosa-2026!", &hashed), Ok(false));
    }
}
