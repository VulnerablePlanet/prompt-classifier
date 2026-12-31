//! Extractor del usuario autenticado a partir del Bearer JWT.
//!
//! Además de verificar la firma y expiración del access token, consulta la
//! sesión (`sid`) para invalidar inmediatamente tokens tras logout, cierre de
//! sesiones, cambio de contraseña o eliminación de cuenta.

use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use sqlx::Row;

use crate::error::ApiError;
use crate::state::AppState;

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub user_id: String,
    pub session_id: String,
    pub email: String,
    pub email_verified: bool,
}

impl AuthUser {
    /// Exige email verificado (D-41) para sincronizar o publicar.
    ///
    /// # Errors
    /// [`ApiError`] `auth.email_not_verified` (403) si falta verificación.
    pub fn require_verified(&self) -> Result<(), ApiError> {
        if self.email_verified {
            Ok(())
        } else {
            Err(ApiError::forbidden(
                "auth.email_not_verified",
                "debes verificar tu email antes de usar esta función",
            ))
        }
    }
}

fn unauthorized() -> ApiError {
    ApiError::unauthorized("auth.unauthorized", "sesión inválida o expirada")
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let raw = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .ok_or_else(unauthorized)?;
        let Some(token) = raw.strip_prefix("Bearer ") else {
            return Err(unauthorized());
        };
        if token.is_empty() || token.chars().any(char::is_whitespace) {
            return Err(unauthorized());
        }

        let claims = state.jwt.verify_access(token).map_err(|_| unauthorized())?;
        let row = sqlx::query(
            "SELECT u.id, u.email::text AS email, (u.email_verified_at IS NOT NULL) AS email_verified
             FROM auth_sessions s
             JOIN users u ON u.id = s.user_id
             WHERE s.id = $1 AND s.user_id = $2
               AND s.revoked_at IS NULL AND s.expires_at > now()",
        )
        .bind(&claims.sid)
        .bind(&claims.sub)
        .fetch_optional(&state.pool)
        .await?;

        let Some(row) = row else {
            return Err(unauthorized());
        };

        Ok(Self {
            user_id: row.try_get("id")?,
            session_id: claims.sid,
            email: row.try_get("email")?,
            email_verified: row.try_get("email_verified")?,
        })
    }
}

/// Igual que [`AuthUser`], pero rechaza cuentas sin email verificado.
#[derive(Debug, Clone)]
pub struct VerifiedUser(pub AuthUser);

impl FromRequestParts<AppState> for VerifiedUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let user = AuthUser::from_request_parts(parts, state).await?;
        user.require_verified()?;
        Ok(Self(user))
    }
}

/// Sesión opcional para rutas públicas que se personalizan si hay cuenta.
///
/// Sin cabecera `Authorization` la petición es anónima. Con una sesión inválida
/// responde 401, para que el cliente la renueve en vez de creer que no hay marcas.
#[derive(Debug, Clone)]
pub struct OptionalUser(pub Option<AuthUser>);

impl FromRequestParts<AppState> for OptionalUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        if !parts.headers.contains_key(AUTHORIZATION) {
            return Ok(Self(None));
        }
        AuthUser::from_request_parts(parts, state)
            .await
            .map(|user| Self(Some(user)))
    }
}
