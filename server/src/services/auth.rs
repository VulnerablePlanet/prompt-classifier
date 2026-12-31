//! Autenticación: registro uniforme, login con bloqueo temporal, rotación de
//! refresh tokens y flujos de verificación/recuperación (D-41).

use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, Row};
use time::{Duration, OffsetDateTime};

use crate::auth_extractor::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::ids::{new_ulid, random_token, sha256_hex};
use crate::security::password::{hash_password, verify_password, PasswordError as HashError};
use crate::services::audit::record_audit;
use crate::state::AppState;
use crate::time_utils::{add_secs, format_ts, now_utc};
use crate::validation::{
    normalize_email, validate_password, EmailError, PasswordError as PolicyError,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserDto {
    pub id: String,
    pub email: String,
    pub email_verified: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthSessionDto {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: i64,
    pub user: UserDto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionDto {
    pub id: String,
    pub created_at: String,
    pub last_used_at: String,
    pub current: bool,
    pub user_agent: Option<String>,
}

fn email_error(error: EmailError) -> ApiError {
    let message = match error {
        EmailError::Empty => "el email es obligatorio",
        EmailError::TooLong => "el email supera la longitud máxima",
        EmailError::Invalid => "el email no tiene un formato válido",
    };
    ApiError::validation("email", "validation.email", message)
}

fn password_error(error: PolicyError) -> ApiError {
    let message = match error {
        PolicyError::TooShort => "la contraseña debe tener al menos 12 caracteres",
        PolicyError::TooLong => "la contraseña supera los 128 caracteres",
        PolicyError::MissingLowercase => "la contraseña debe incluir una minúscula",
        PolicyError::MissingUppercase => "la contraseña debe incluir una mayúscula",
        PolicyError::MissingDigit => "la contraseña debe incluir un dígito",
        PolicyError::MissingSymbol => "la contraseña debe incluir un símbolo",
        PolicyError::Common => "la contraseña es demasiado común",
    };
    ApiError::validation("password", "validation.password", message)
}

fn invalid_credentials() -> ApiError {
    ApiError::unauthorized("auth.invalid_credentials", "email o contraseña incorrectos")
}

fn invalid_refresh() -> ApiError {
    ApiError::unauthorized("auth.invalid_refresh", "sesión inválida o expirada")
}

fn invalid_token() -> ApiError {
    ApiError::validation(
        "token",
        "auth.invalid_token",
        "token inválido, usado o expirado",
    )
}

fn internal_hash(_: HashError) -> ApiError {
    ApiError::internal()
}

fn user_from_row(row: &sqlx::postgres::PgRow) -> Result<UserDto, sqlx::Error> {
    let verified_at: Option<OffsetDateTime> = row.try_get("email_verified_at")?;
    let created_at: OffsetDateTime = row.try_get("created_at")?;
    Ok(UserDto {
        id: row.try_get("id")?,
        email: row.try_get("email")?,
        email_verified: verified_at.is_some(),
        created_at: format_ts(created_at),
    })
}

fn truncate_user_agent(raw: Option<&str>) -> Option<String> {
    raw.map(|value| value.chars().take(256).collect::<String>())
}

fn retry_after_secs(until: OffsetDateTime, now: OffsetDateTime) -> u64 {
    let remaining = (until - now).whole_seconds().max(1);
    u64::try_from(remaining).unwrap_or(1)
}

async fn start_session(
    state: &AppState,
    conn: &mut PgConnection,
    user_id: &str,
    user_agent: Option<&str>,
) -> Result<(String, String), sqlx::Error> {
    let now = now_utc();
    let session_id = new_ulid();
    let session_expires = add_secs(now, state.config.refresh_token_ttl_secs);
    sqlx::query(
        "INSERT INTO auth_sessions (id, user_id, created_at, last_used_at, expires_at, user_agent)
         VALUES ($1, $2, $3, $3, $4, $5)",
    )
    .bind(&session_id)
    .bind(user_id)
    .bind(now)
    .bind(session_expires)
    .bind(truncate_user_agent(user_agent))
    .execute(&mut *conn)
    .await?;

    let refresh_token = random_token();
    let token_hash = sha256_hex(&refresh_token);
    let token_expires = add_secs(now, state.config.refresh_token_ttl_secs);
    sqlx::query(
        "INSERT INTO refresh_tokens (id, session_id, token_hash, created_at, expires_at)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(new_ulid())
    .bind(&session_id)
    .bind(&token_hash)
    .bind(now)
    .bind(token_expires)
    .execute(&mut *conn)
    .await?;

    Ok((session_id, refresh_token))
}

/// Registra una cuenta y envía el correo de verificación.
///
/// La respuesta externa siempre es 202 (no revela si el email ya existía).
/// Para cuentas existentes se ejecuta igualmente el hash Argon2id para
/// mantener un coste de tiempo homogéneo; no se reenvía correo.
///
/// # Errors
/// [`ApiError`] de validación o error interno de base de datos.
pub async fn register(state: &AppState, raw_email: &str, password: &str) -> ApiResult<()> {
    let email = normalize_email(raw_email).map_err(email_error)?;
    validate_password(password).map_err(password_error)?;

    // Coste homogéneo exista o no la cuenta.
    let password_hash = hash_password(password.to_string())
        .await
        .map_err(internal_hash)?;

    let existing = sqlx::query("SELECT id FROM users WHERE email = $1::citext")
        .bind(&email)
        .fetch_optional(&state.pool)
        .await?;
    if existing.is_some() {
        return Ok(());
    }

    let now = now_utc();
    let user_id = new_ulid();
    let verification_token = random_token();
    let token_hash = sha256_hex(&verification_token);
    let expires_at = add_secs(now, state.config.email_verification_ttl_secs);

    let mut tx = state.pool.begin().await?;
    let inserted = sqlx::query(
        "INSERT INTO users (id, email, password_hash, created_at, updated_at)
         VALUES ($1, $2::citext, $3, $4, $4)",
    )
    .bind(&user_id)
    .bind(&email)
    .bind(&password_hash)
    .bind(now)
    .execute(&mut *tx)
    .await;

    match inserted {
        Ok(_) => {}
        Err(sqlx::Error::Database(db)) if db.is_unique_violation() => {
            // Carrera de registro concurrente: misma respuesta uniforme.
            tx.rollback().await?;
            return Ok(());
        }
        Err(error) => return Err(error.into()),
    }

    sqlx::query(
        "INSERT INTO email_verification_tokens (id, user_id, token_hash, created_at, expires_at)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(new_ulid())
    .bind(&user_id)
    .bind(&token_hash)
    .bind(now)
    .bind(expires_at)
    .execute(&mut *tx)
    .await?;

    record_audit(
        &mut tx,
        Some(&user_id),
        "user",
        "auth.register",
        Some("user"),
        Some(&user_id),
        None,
    )
    .await?;

    tx.commit().await?;

    if state
        .email
        .send_verification(&email, &verification_token)
        .await
        .is_err()
    {
        tracing::error!(user_id = %user_id, "no se pudo enviar el correo de verificación");
    }
    Ok(())
}

async fn check_lock(state: &AppState, email_hash: &str) -> ApiResult<()> {
    let row = sqlx::query("SELECT locked_until FROM login_attempts WHERE email_hash = $1")
        .bind(email_hash)
        .fetch_optional(&state.pool)
        .await?;
    if let Some(row) = row {
        let locked_until: Option<OffsetDateTime> = row.try_get("locked_until")?;
        if let Some(until) = locked_until {
            let now = now_utc();
            if until > now {
                return Err(ApiError::too_many(
                    "auth.locked",
                    "demasiados intentos fallidos; inténtalo más tarde",
                    retry_after_secs(until, now),
                ));
            }
        }
    }
    Ok(())
}

async fn record_failure(
    state: &AppState,
    email_hash: &str,
) -> Result<Option<OffsetDateTime>, sqlx::Error> {
    let now = now_utc();
    let window = Duration::seconds(state.config.lockout_failure_window_secs);
    let mut tx = state.pool.begin().await?;
    let row = sqlx::query(
        "SELECT failed_count, last_failed_at, locked_until
         FROM login_attempts WHERE email_hash = $1 FOR UPDATE",
    )
    .bind(email_hash)
    .fetch_optional(&mut *tx)
    .await?;

    let (count, first_failed) = match &row {
        None => (1i64, now),
        Some(row) => {
            let failed_count: i32 = row.try_get("failed_count")?;
            let failed_count = i64::from(failed_count);
            let last_failed: OffsetDateTime = row.try_get("last_failed_at")?;
            let locked_until: Option<OffsetDateTime> = row.try_get("locked_until")?;
            if let Some(until) = locked_until.filter(|until| *until > now) {
                tx.commit().await?;
                return Ok(Some(until));
            }
            if now - last_failed > window {
                (1, now)
            } else {
                (failed_count.saturating_add(1), now)
            }
        }
    };
    let existed = row.is_some();

    let locked_until = if count >= state.config.lockout_threshold {
        Some(add_secs(now, state.config.lockout_duration_secs))
    } else {
        None
    };

    if existed {
        sqlx::query(
            "UPDATE login_attempts
             SET failed_count = $2, first_failed_at = $3, last_failed_at = $4, locked_until = $5
             WHERE email_hash = $1",
        )
        .bind(email_hash)
        .bind(count)
        .bind(first_failed)
        .bind(now)
        .bind(locked_until)
        .execute(&mut *tx)
        .await?;
    } else {
        sqlx::query(
            "INSERT INTO login_attempts
                (email_hash, failed_count, first_failed_at, last_failed_at, locked_until)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(email_hash)
        .bind(count)
        .bind(first_failed)
        .bind(now)
        .bind(locked_until)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(locked_until)
}

/// Inicia sesión emitiendo access + refresh tokens.
///
/// Email inexistente y contraseña incorrecta devuelven el mismo error; el
/// bloqueo temporal se aplica por hash de email (exista o no la cuenta).
///
/// # Errors
/// [`ApiError`] 401 credenciales, 403 email sin verificar, 429 bloqueo o
/// error interno.
pub async fn login(
    state: &AppState,
    raw_email: &str,
    password: &str,
    user_agent: Option<&str>,
) -> ApiResult<AuthSessionDto> {
    let Ok(email) = normalize_email(raw_email) else {
        return Err(invalid_credentials());
    };
    if password.is_empty() || password.chars().count() > 128 {
        return Err(invalid_credentials());
    }
    let email_hash = sha256_hex(&email);
    check_lock(state, &email_hash).await?;

    let row = sqlx::query(
        "SELECT id, email::text AS email, password_hash, email_verified_at, created_at
         FROM users WHERE email = $1::citext",
    )
    .bind(&email)
    .fetch_optional(&state.pool)
    .await?;

    let Some(row) = row else {
        let _ = verify_password(password.to_string(), (*state.dummy_password_hash).clone())
            .await
            .map_err(internal_hash)?;
        if let Some(until) = record_failure(state, &email_hash).await? {
            return Err(ApiError::too_many(
                "auth.locked",
                "demasiados intentos fallidos; inténtalo más tarde",
                retry_after_secs(until, now_utc()),
            ));
        }
        return Err(invalid_credentials());
    };

    let user_id: String = row.try_get("id")?;
    let stored_hash: String = row.try_get("password_hash")?;
    let matched = verify_password(password.to_string(), stored_hash)
        .await
        .map_err(internal_hash)?;
    if !matched {
        if let Some(until) = record_failure(state, &email_hash).await? {
            return Err(ApiError::too_many(
                "auth.locked",
                "demasiados intentos fallidos; inténtalo más tarde",
                retry_after_secs(until, now_utc()),
            ));
        }
        return Err(invalid_credentials());
    }

    let user = user_from_row(&row)?;
    if !user.email_verified {
        return Err(ApiError::forbidden(
            "auth.email_not_verified",
            "debes verificar tu email antes de iniciar sesión",
        ));
    }

    let mut tx = state.pool.begin().await?;
    sqlx::query("DELETE FROM login_attempts WHERE email_hash = $1")
        .bind(&email_hash)
        .execute(&mut *tx)
        .await?;
    let (session_id, refresh_token) = start_session(state, &mut tx, &user_id, user_agent).await?;
    record_audit(
        &mut tx,
        Some(&user_id),
        "user",
        "auth.login",
        Some("session"),
        Some(&session_id),
        None,
    )
    .await?;
    tx.commit().await?;

    let (access_token, expires_in) = state
        .jwt
        .issue_access(&user.id, &session_id)
        .map_err(|_| ApiError::internal())?;
    Ok(AuthSessionDto {
        access_token,
        refresh_token,
        expires_in,
        user,
    })
}

/// Rota el refresh token; detecta reutilización y revoca la familia completa.
///
/// # Errors
/// [`ApiError`] 401 si el token no es válido, expiró o fue reutilizado.
pub async fn refresh(state: &AppState, refresh_token: &str) -> ApiResult<AuthSessionDto> {
    if refresh_token.is_empty() || refresh_token.len() > 512 {
        return Err(invalid_refresh());
    }
    let token_hash = sha256_hex(refresh_token);
    let now = now_utc();
    let mut tx = state.pool.begin().await?;

    let row = sqlx::query(
        "SELECT rt.id AS refresh_id, rt.used_at, rt.revoked_at, rt.expires_at,
                rt.session_id, s.user_id AS session_user_id,
                s.revoked_at AS session_revoked,
                s.expires_at AS session_expires,
                u.id AS id, u.email::text AS email, u.email_verified_at, u.created_at
         FROM refresh_tokens rt
         JOIN auth_sessions s ON s.id = rt.session_id
         JOIN users u ON u.id = s.user_id
         WHERE rt.token_hash = $1
         FOR UPDATE OF rt",
    )
    .bind(&token_hash)
    .fetch_optional(&mut *tx)
    .await?;

    let Some(row) = row else {
        return Err(invalid_refresh());
    };

    let used_at: Option<OffsetDateTime> = row.try_get("used_at")?;
    let token_revoked: Option<OffsetDateTime> = row.try_get("revoked_at")?;
    let session_revoked: Option<OffsetDateTime> = row.try_get("session_revoked")?;
    let token_expires: OffsetDateTime = row.try_get("expires_at")?;
    let session_expires: OffsetDateTime = row.try_get("session_expires")?;
    let session_id: String = row.try_get("session_id")?;
    let user_id: String = row.try_get("session_user_id")?;

    if used_at.is_some() {
        // Reutilización de un refresh ya rotado: revocar toda la familia.
        revoke_session(&mut tx, &session_id, &user_id, now).await?;
        record_audit(
            &mut tx,
            Some(&user_id),
            "system",
            "auth.refresh_reuse_detected",
            Some("session"),
            Some(&session_id),
            None,
        )
        .await?;
        tx.commit().await?;
        return Err(invalid_refresh());
    }
    if token_revoked.is_some()
        || session_revoked.is_some()
        || token_expires <= now
        || session_expires <= now
    {
        return Err(invalid_refresh());
    }

    let old_token_id: String = row.try_get("refresh_id")?;
    sqlx::query("UPDATE refresh_tokens SET used_at = $2 WHERE id = $1")
        .bind(&old_token_id)
        .bind(now)
        .execute(&mut *tx)
        .await?;

    let new_refresh = random_token();
    let new_hash = sha256_hex(&new_refresh);
    let new_id = new_ulid();
    let new_expires = add_secs(now, state.config.refresh_token_ttl_secs);
    sqlx::query(
        "INSERT INTO refresh_tokens (id, session_id, token_hash, created_at, expires_at)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(&new_id)
    .bind(&session_id)
    .bind(&new_hash)
    .bind(now)
    .bind(new_expires)
    .execute(&mut *tx)
    .await?;

    sqlx::query("UPDATE refresh_tokens SET replaced_by_id = $2 WHERE id = $1")
        .bind(&old_token_id)
        .bind(&new_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("UPDATE auth_sessions SET last_used_at = $2 WHERE id = $1")
        .bind(&session_id)
        .bind(now)
        .execute(&mut *tx)
        .await?;

    let user = user_from_row(&row)?;
    tx.commit().await?;

    let (access_token, expires_in) = state
        .jwt
        .issue_access(&user.id, &session_id)
        .map_err(|_| ApiError::internal())?;
    Ok(AuthSessionDto {
        access_token,
        refresh_token: new_refresh,
        expires_in,
        user,
    })
}

async fn revoke_session(
    conn: &mut PgConnection,
    session_id: &str,
    user_id: &str,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE auth_sessions SET revoked_at = $3
         WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL",
    )
    .bind(session_id)
    .bind(user_id)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "UPDATE refresh_tokens SET revoked_at = $2
         WHERE session_id = $1 AND revoked_at IS NULL",
    )
    .bind(session_id)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Cierra la sesión actual (revoca el refresh y el access token de esa sesión).
///
/// # Errors
/// [`ApiError`] interno si falla la transacción.
pub async fn logout(
    state: &AppState,
    auth: &AuthUser,
    refresh_token: Option<&str>,
) -> ApiResult<()> {
    let now = now_utc();
    let mut tx = state.pool.begin().await?;
    if let Some(raw) = refresh_token.filter(|value| !value.is_empty()) {
        let token_hash = sha256_hex(raw);
        sqlx::query(
            "UPDATE refresh_tokens rt SET revoked_at = $3
             FROM auth_sessions s
             WHERE rt.token_hash = $1 AND rt.session_id = $2
               AND s.id = rt.session_id AND s.user_id = $4
               AND rt.revoked_at IS NULL",
        )
        .bind(&token_hash)
        .bind(&auth.session_id)
        .bind(now)
        .bind(&auth.user_id)
        .execute(&mut *tx)
        .await?;
    }
    revoke_session(&mut tx, &auth.session_id, &auth.user_id, now).await?;
    record_audit(
        &mut tx,
        Some(&auth.user_id),
        "user",
        "auth.logout",
        Some("session"),
        Some(&auth.session_id),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Verifica el email con un token de un solo uso.
///
/// # Errors
/// [`ApiError`] 400 si el token es inválido, usado o expirado.
pub async fn verify_email(state: &AppState, token: &str) -> ApiResult<()> {
    if token.is_empty() || token.len() > 512 {
        return Err(invalid_token());
    }
    let token_hash = sha256_hex(token);
    let now = now_utc();
    let mut tx = state.pool.begin().await?;
    let row = sqlx::query(
        "SELECT id, user_id, expires_at, used_at
         FROM email_verification_tokens WHERE token_hash = $1 FOR UPDATE",
    )
    .bind(&token_hash)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = row else {
        return Err(invalid_token());
    };
    let used_at: Option<OffsetDateTime> = row.try_get("used_at")?;
    let expires_at: OffsetDateTime = row.try_get("expires_at")?;
    if used_at.is_some() || expires_at <= now {
        return Err(invalid_token());
    }
    let token_id: String = row.try_get("id")?;
    let user_id: String = row.try_get("user_id")?;

    sqlx::query("UPDATE email_verification_tokens SET used_at = $2 WHERE id = $1")
        .bind(&token_id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE users
         SET email_verified_at = COALESCE(email_verified_at, $2), updated_at = $2
         WHERE id = $1",
    )
    .bind(&user_id)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    record_audit(
        &mut tx,
        Some(&user_id),
        "user",
        "auth.email_verified",
        Some("user"),
        Some(&user_id),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Solicita recuperación de contraseña (respuesta externa uniforme 202).
///
/// # Errors
/// [`ApiError`] interno si falla la base de datos.
pub async fn forgot_password(state: &AppState, raw_email: &str) -> ApiResult<()> {
    let Ok(email) = normalize_email(raw_email) else {
        return Ok(());
    };
    let row = sqlx::query("SELECT id FROM users WHERE email = $1::citext")
        .bind(&email)
        .fetch_optional(&state.pool)
        .await?;
    let Some(row) = row else {
        return Ok(());
    };
    let user_id: String = row.try_get("id")?;
    let now = now_utc();
    let reset_token = random_token();
    let token_hash = sha256_hex(&reset_token);
    let expires_at = add_secs(now, state.config.password_reset_ttl_secs);
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO password_reset_tokens (id, user_id, token_hash, created_at, expires_at)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(new_ulid())
    .bind(&user_id)
    .bind(&token_hash)
    .bind(now)
    .bind(expires_at)
    .execute(&mut *tx)
    .await?;
    record_audit(
        &mut tx,
        Some(&user_id),
        "user",
        "auth.password_reset_requested",
        Some("user"),
        Some(&user_id),
        None,
    )
    .await?;
    tx.commit().await?;

    if state
        .email
        .send_password_reset(&email, &reset_token)
        .await
        .is_err()
    {
        tracing::error!(user_id = %user_id, "no se pudo enviar el correo de recuperación");
    }
    Ok(())
}

/// Restablece la contraseña, verifica el correo y revoca todas las sesiones.
///
/// # Errors
/// [`ApiError`] de validación o token inválido/expirado.
pub async fn reset_password(state: &AppState, token: &str, password: &str) -> ApiResult<()> {
    validate_password(password).map_err(password_error)?;
    if token.is_empty() || token.len() > 512 {
        return Err(invalid_token());
    }
    let password_hash = hash_password(password.to_string())
        .await
        .map_err(internal_hash)?;
    let token_hash = sha256_hex(token);
    let now = now_utc();
    let mut tx = state.pool.begin().await?;
    let row = sqlx::query(
        "SELECT id, user_id, expires_at, used_at
         FROM password_reset_tokens WHERE token_hash = $1 FOR UPDATE",
    )
    .bind(&token_hash)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = row else {
        return Err(invalid_token());
    };
    let used_at: Option<OffsetDateTime> = row.try_get("used_at")?;
    let expires_at: OffsetDateTime = row.try_get("expires_at")?;
    if used_at.is_some() || expires_at <= now {
        return Err(invalid_token());
    }
    let token_id: String = row.try_get("id")?;
    let user_id: String = row.try_get("user_id")?;

    sqlx::query("UPDATE password_reset_tokens SET used_at = $2 WHERE id = $1")
        .bind(&token_id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    // El enlace llegó al correo de la cuenta: usarlo también lo verifica. Es la
    // salida de quien perdió el código inicial, que no se puede volver a pedir.
    sqlx::query(
        "UPDATE users
         SET password_hash = $2, updated_at = $3,
             email_verified_at = COALESCE(email_verified_at, $3)
         WHERE id = $1",
    )
    .bind(&user_id)
    .bind(&password_hash)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE auth_sessions SET revoked_at = $2
         WHERE user_id = $1 AND revoked_at IS NULL",
    )
    .bind(&user_id)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE refresh_tokens rt SET revoked_at = $2
         FROM auth_sessions s
         WHERE rt.session_id = s.id AND s.user_id = $1 AND rt.revoked_at IS NULL",
    )
    .bind(&user_id)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    record_audit(
        &mut tx,
        Some(&user_id),
        "user",
        "auth.password_reset",
        Some("user"),
        Some(&user_id),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}
