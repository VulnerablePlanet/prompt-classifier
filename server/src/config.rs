//! Configuración del servidor por variables de entorno.

use std::fmt;
use std::path::PathBuf;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;

/// Clave pública Ed25519 (SPKI DER) asociada a un `kid`.
#[derive(Clone)]
pub struct JwtVerifyKey {
    pub kid: String,
    pub der: Vec<u8>,
}

#[derive(thiserror::Error, Debug)]
pub enum ConfigError {
    #[error("variable de entorno inválida {name}: {reason}")]
    InvalidVar { name: &'static str, reason: String },
    #[error("falta la variable de entorno obligatoria {0}")]
    Missing(&'static str),
    #[error("configuración insegura para producción: {0}")]
    InsecureProduction(&'static str),
}

/// Configuración completa del servicio.
#[derive(Clone)]
pub struct Config {
    pub app_env: String,
    pub bind_addr: String,
    pub database_url: String,
    pub database_max_connections: u32,
    pub trust_proxy: bool,

    pub jwt_issuer: String,
    pub jwt_signing_kid: String,
    pub jwt_signing_key_der: Option<Vec<u8>>,
    pub jwt_verify_keys: Vec<JwtVerifyKey>,

    pub access_token_ttl_secs: i64,
    pub refresh_token_ttl_secs: i64,
    pub email_verification_ttl_secs: i64,
    pub password_reset_ttl_secs: i64,

    pub lockout_threshold: i64,
    pub lockout_failure_window_secs: i64,
    pub lockout_duration_secs: i64,

    pub daily_publish_quota: i64,
    pub auto_hide_report_threshold: i64,

    pub rate_limit_general_per_min: u32,
    pub rate_limit_auth_per_min: u32,
    pub rate_limit_publish_per_min: u32,
    pub rate_limit_reports_per_min: u32,

    pub email_outbox_dir: Option<PathBuf>,
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Nunca imprimir claves ni material de firma.
        f.debug_struct("Config")
            .field("app_env", &self.app_env)
            .field("bind_addr", &self.bind_addr)
            .field("trust_proxy", &self.trust_proxy)
            .field("jwt_signing_kid", &self.jwt_signing_kid)
            .field(
                "jwt_signing_key_der",
                &self.jwt_signing_key_der.as_ref().map(|_| "***"),
            )
            .field("jwt_verify_keys", &self.jwt_verify_keys.len())
            .field("email_outbox_dir", &self.email_outbox_dir)
            .finish_non_exhaustive()
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            app_env: "development".to_string(),
            bind_addr: "127.0.0.1:8080".to_string(),
            database_url: String::new(),
            database_max_connections: 10,
            trust_proxy: false,
            jwt_issuer: "promptvault-api".to_string(),
            jwt_signing_kid: "k1".to_string(),
            jwt_signing_key_der: None,
            jwt_verify_keys: Vec::new(),
            access_token_ttl_secs: 900,
            refresh_token_ttl_secs: 30 * 24 * 60 * 60,
            email_verification_ttl_secs: 24 * 60 * 60,
            password_reset_ttl_secs: 15 * 60,
            lockout_threshold: 10,
            lockout_failure_window_secs: 15 * 60,
            lockout_duration_secs: 15 * 60,
            daily_publish_quota: 20,
            auto_hide_report_threshold: 3,
            rate_limit_general_per_min: 600,
            rate_limit_auth_per_min: 60,
            rate_limit_publish_per_min: 30,
            rate_limit_reports_per_min: 30,
            email_outbox_dir: None,
        }
    }
}

impl Config {
    /// Construye la configuración desde el entorno del proceso.
    ///
    /// # Errors
    /// [`ConfigError`] si una variable es inválida o falta un secreto obligatorio.
    pub fn from_env() -> Result<Self, ConfigError> {
        let mut cfg = Self::default();

        if let Some(value) = env_opt("APP_ENV") {
            cfg.app_env = value;
        }
        if let Some(value) = env_opt("BIND_ADDR") {
            cfg.bind_addr = value;
        }
        cfg.database_url =
            std::env::var("DATABASE_URL").map_err(|_| ConfigError::Missing("DATABASE_URL"))?;
        cfg.database_max_connections =
            parse_env("DATABASE_MAX_CONNECTIONS", cfg.database_max_connections)?;
        cfg.trust_proxy = parse_env("TRUST_PROXY", cfg.trust_proxy)?;

        if let Some(value) = env_opt("JWT_ISSUER") {
            cfg.jwt_issuer = value;
        }
        if let Some(value) = env_opt("JWT_SIGNING_KID") {
            cfg.jwt_signing_kid = value;
        }
        if let Some(value) = env_opt("JWT_SIGNING_KEY_DER_B64") {
            let der = BASE64
                .decode(value.as_bytes())
                .map_err(|_| ConfigError::InvalidVar {
                    name: "JWT_SIGNING_KEY_DER_B64",
                    reason: "base64 inválido".to_string(),
                })?;
            if der.is_empty() {
                return Err(ConfigError::InvalidVar {
                    name: "JWT_SIGNING_KEY_DER_B64",
                    reason: "clave vacía".to_string(),
                });
            }
            cfg.jwt_signing_key_der = Some(der);
        }
        if let Some(value) = env_opt("JWT_VERIFY_KEYS_JSON") {
            let parsed: std::collections::BTreeMap<String, String> =
                serde_json::from_str(&value).map_err(|_| ConfigError::InvalidVar {
                    name: "JWT_VERIFY_KEYS_JSON",
                    reason: "JSON inválido (esperado objeto kid → base64)".to_string(),
                })?;
            for (kid, encoded) in parsed {
                let der =
                    BASE64
                        .decode(encoded.as_bytes())
                        .map_err(|_| ConfigError::InvalidVar {
                            name: "JWT_VERIFY_KEYS_JSON",
                            reason: format!("clave base64 inválida para kid {kid}"),
                        })?;
                cfg.jwt_verify_keys.push(JwtVerifyKey { kid, der });
            }
        }

        cfg.access_token_ttl_secs = parse_env("ACCESS_TOKEN_TTL_SECS", cfg.access_token_ttl_secs)?;
        cfg.refresh_token_ttl_secs =
            parse_env("REFRESH_TOKEN_TTL_SECS", cfg.refresh_token_ttl_secs)?;
        cfg.email_verification_ttl_secs = parse_env(
            "EMAIL_VERIFICATION_TTL_SECS",
            cfg.email_verification_ttl_secs,
        )?;
        cfg.password_reset_ttl_secs =
            parse_env("PASSWORD_RESET_TTL_SECS", cfg.password_reset_ttl_secs)?;
        cfg.lockout_threshold = parse_env("LOCKOUT_THRESHOLD", cfg.lockout_threshold)?;
        cfg.lockout_failure_window_secs = parse_env(
            "LOCKOUT_FAILURE_WINDOW_SECS",
            cfg.lockout_failure_window_secs,
        )?;
        cfg.lockout_duration_secs = parse_env("LOCKOUT_DURATION_SECS", cfg.lockout_duration_secs)?;
        cfg.daily_publish_quota = parse_env("DAILY_PUBLISH_QUOTA", cfg.daily_publish_quota)?;
        cfg.auto_hide_report_threshold =
            parse_env("AUTO_HIDE_REPORT_THRESHOLD", cfg.auto_hide_report_threshold)?;
        cfg.rate_limit_general_per_min =
            parse_env("RATE_LIMIT_GENERAL_PER_MIN", cfg.rate_limit_general_per_min)?;
        cfg.rate_limit_auth_per_min =
            parse_env("RATE_LIMIT_AUTH_PER_MIN", cfg.rate_limit_auth_per_min)?;
        cfg.rate_limit_publish_per_min =
            parse_env("RATE_LIMIT_PUBLISH_PER_MIN", cfg.rate_limit_publish_per_min)?;
        cfg.rate_limit_reports_per_min =
            parse_env("RATE_LIMIT_REPORTS_PER_MIN", cfg.rate_limit_reports_per_min)?;
        cfg.email_outbox_dir = env_opt("EMAIL_OUTBOX_DIR").map(PathBuf::from);

        cfg.validate()?;
        Ok(cfg)
    }

    /// `true` si el entorno es producción.
    #[must_use]
    pub fn is_production(&self) -> bool {
        self.app_env.eq_ignore_ascii_case("production")
    }

    /// Valida invariantes de configuración.
    ///
    /// # Errors
    /// [`ConfigError`] si hay valores fuera de rango o faltan secretos en producción.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.access_token_ttl_secs <= 0
            || self.refresh_token_ttl_secs <= 0
            || self.email_verification_ttl_secs <= 0
            || self.password_reset_ttl_secs <= 0
        {
            return Err(ConfigError::InvalidVar {
                name: "ttl",
                reason: "los TTL deben ser positivos".to_string(),
            });
        }
        if self.lockout_threshold <= 0
            || self.lockout_failure_window_secs <= 0
            || self.lockout_duration_secs <= 0
            || self.daily_publish_quota <= 0
            || self.auto_hide_report_threshold <= 0
        {
            return Err(ConfigError::InvalidVar {
                name: "limits",
                reason: "los límites y cuotas deben ser positivos".to_string(),
            });
        }
        if self.rate_limit_general_per_min == 0
            || self.rate_limit_auth_per_min == 0
            || self.rate_limit_publish_per_min == 0
            || self.rate_limit_reports_per_min == 0
        {
            return Err(ConfigError::InvalidVar {
                name: "rate_limit",
                reason: "los límites de tasa deben ser positivos".to_string(),
            });
        }
        if self.database_max_connections == 0 {
            return Err(ConfigError::InvalidVar {
                name: "DATABASE_MAX_CONNECTIONS",
                reason: "debe ser mayor que cero".to_string(),
            });
        }
        if self.is_production() {
            if self.jwt_signing_key_der.is_none() {
                return Err(ConfigError::InsecureProduction(
                    "JWT_SIGNING_KEY_DER_B64 es obligatoria en producción",
                ));
            }
            if self.email_outbox_dir.is_none() {
                return Err(ConfigError::InsecureProduction(
                    "falta un proveedor de correo transaccional configurado (D-40/D-44)",
                ));
            }
        }
        Ok(())
    }
}

fn env_opt(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

fn parse_env<T>(name: &'static str, default: T) -> Result<T, ConfigError>
where
    T: std::str::FromStr,
{
    match env_opt(name) {
        None => Ok(default),
        Some(value) => value.parse::<T>().map_err(|_| ConfigError::InvalidVar {
            name,
            reason: "valor con formato inválido".to_string(),
        }),
    }
}
