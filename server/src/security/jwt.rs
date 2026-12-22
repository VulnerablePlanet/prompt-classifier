//! Access tokens JWT firmados con EdDSA (Ed25519) y `kid` rotativo (D-41).
//!
//! Los refresh tokens son opacos y viven hasheados en PostgreSQL; aquí solo
//! se emiten y verifican los access tokens de vida corta.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use ed25519_dalek::pkcs8::{DecodePrivateKey, DecodePublicKey, EncodePrivateKey};
use ed25519_dalek::SigningKey;
use jsonwebtoken::{
    decode, decode_header, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation,
};
use rand::rngs::OsRng;
use rand::RngCore;
use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::time_utils::now_utc;

#[derive(Debug, thiserror::Error)]
pub enum JwtInitError {
    #[error("la clave privada Ed25519 configurada no es PKCS#8 DER válida")]
    InvalidSigningKey,
    #[error("no se pudo generar la clave efímera de desarrollo")]
    EphemeralKey,
    #[error("configuración de claves JWT inválida: {0}")]
    InvalidConfig(&'static str),
}

#[derive(Debug, thiserror::Error)]
pub enum JwtError {
    #[error("token inválido")]
    Invalid,
    #[error("error criptográfico: {0}")]
    Crypto(#[from] jsonwebtoken::errors::Error),
}

/// Claims del access token. `sid` identifica la sesión/familia revocable.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessClaims {
    pub sub: String,
    pub sid: String,
    pub iat: i64,
    pub exp: i64,
    pub iss: String,
}

pub struct JwtKeys {
    signing_kid: String,
    encoding: EncodingKey,
    verify: HashMap<String, DecodingKey>,
    issuer: String,
    access_ttl_secs: i64,
}

impl fmt::Debug for JwtKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JwtKeys")
            .field("signing_kid", &self.signing_kid)
            .field("verify_kids", &self.verify.keys().collect::<Vec<_>>())
            .field("issuer", &self.issuer)
            .finish_non_exhaustive()
    }
}

/// Extrae la clave pública cruda de 32 bytes desde SPKI DER o desde la clave
/// cruda. El proveedor `rust_crypto` de `jsonwebtoken` usa la clave cruda.
fn public_raw_from_der(der: &[u8]) -> Result<[u8; 32], JwtInitError> {
    if let Ok(verifying) = ed25519_dalek::VerifyingKey::from_public_key_der(der) {
        return Ok(verifying.to_bytes());
    }
    <[u8; 32]>::try_from(der).map_err(|_| JwtInitError::InvalidSigningKey)
}

fn derive_public_raw(signing_key_der: &[u8]) -> Result<[u8; 32], JwtInitError> {
    let signing =
        SigningKey::from_pkcs8_der(signing_key_der).map_err(|_| JwtInitError::InvalidSigningKey)?;
    Ok(signing.verifying_key().to_bytes())
}

fn generate_ephemeral() -> Result<(Vec<u8>, [u8; 32]), JwtInitError> {
    let mut seed = [0u8; 32];
    OsRng.fill_bytes(&mut seed);
    let signing = SigningKey::from_bytes(&seed);
    let private = signing
        .to_pkcs8_der()
        .map_err(|_| JwtInitError::EphemeralKey)?;
    Ok((
        private.as_bytes().to_vec(),
        signing.verifying_key().to_bytes(),
    ))
}

impl JwtKeys {
    /// Construye las claves desde la configuración.
    ///
    /// En desarrollo/test sin clave configurada genera una efímera; en
    /// producción la ausencia de clave ya la rechaza [`Config::validate`].
    ///
    /// # Errors
    /// [`JwtInitError`] si las claves configuradas no son válidas.
    pub fn from_config(config: &Config) -> Result<Arc<Self>, JwtInitError> {
        let mut verify = HashMap::new();
        for key in &config.jwt_verify_keys {
            if key.kid.trim().is_empty() {
                return Err(JwtInitError::InvalidConfig("kid vacío"));
            }
            let raw = public_raw_from_der(&key.der)
                .map_err(|_| JwtInitError::InvalidConfig("clave pública Ed25519 inválida"))?;
            verify.insert(key.kid.clone(), DecodingKey::from_ed_der(&raw));
        }

        let (signing_der, signing_kid, signing_public_raw) = match &config.jwt_signing_key_der {
            Some(der) => {
                let raw = derive_public_raw(der)?;
                (der.clone(), config.jwt_signing_kid.clone(), Some(raw))
            }
            None => {
                if config.is_production() {
                    return Err(JwtInitError::InvalidConfig(
                        "JWT_SIGNING_KEY_DER_B64 obligatoria en producción",
                    ));
                }
                let (private, public_raw) = generate_ephemeral()?;
                (private, config.jwt_signing_kid.clone(), Some(public_raw))
            }
        };
        if signing_kid.trim().is_empty() {
            return Err(JwtInitError::InvalidConfig("kid de firma vacío"));
        }
        if !verify.contains_key(&signing_kid) {
            let raw = signing_public_raw.ok_or(JwtInitError::InvalidSigningKey)?;
            verify.insert(signing_kid.clone(), DecodingKey::from_ed_der(&raw));
        }
        if config.jwt_signing_key_der.is_some() {
            // Valida el formato PKCS#8 al arrancar, no en el primer login.
            SigningKey::from_pkcs8_der(&signing_der)
                .map_err(|_| JwtInitError::InvalidSigningKey)?;
        }

        Ok(Arc::new(Self {
            signing_kid,
            encoding: EncodingKey::from_ed_der(&signing_der),
            verify,
            issuer: config.jwt_issuer.clone(),
            access_ttl_secs: config.access_token_ttl_secs,
        }))
    }

    /// Emite un access token para `user_id` + sesión `session_id`.
    ///
    /// # Errors
    /// [`JwtError`] si falla la firma.
    pub fn issue_access(&self, user_id: &str, session_id: &str) -> Result<(String, i64), JwtError> {
        let now = now_utc().unix_timestamp();
        let claims = AccessClaims {
            sub: user_id.to_string(),
            sid: session_id.to_string(),
            iat: now,
            exp: now + self.access_ttl_secs,
            iss: self.issuer.clone(),
        };
        let mut header = Header::new(Algorithm::EdDSA);
        header.kid = Some(self.signing_kid.clone());
        let token = encode(&header, &claims, &self.encoding)?;
        Ok((token, self.access_ttl_secs))
    }

    /// Verifica firma, `kid`, `iss`, `exp` y claims mínimos.
    ///
    /// # Errors
    /// [`JwtError`] si el token no es válido.
    pub fn verify_access(&self, token: &str) -> Result<AccessClaims, JwtError> {
        let header = decode_header(token).map_err(|_| JwtError::Invalid)?;
        if header.alg != Algorithm::EdDSA {
            return Err(JwtError::Invalid);
        }
        let Some(kid) = header.kid.as_deref() else {
            return Err(JwtError::Invalid);
        };
        let Some(key) = self.verify.get(kid) else {
            return Err(JwtError::Invalid);
        };
        let mut validation = Validation::new(Algorithm::EdDSA);
        validation.leeway = 0;
        validation.validate_exp = true;
        validation.set_issuer(&[self.issuer.as_str()]);
        validation.set_required_spec_claims(&["exp", "iss", "sub"]);
        let data =
            decode::<AccessClaims>(token, key, &validation).map_err(|_| JwtError::Invalid)?;
        if data.claims.sub.is_empty() || data.claims.sid.is_empty() {
            return Err(JwtError::Invalid);
        }
        Ok(data.claims)
    }
}

/// Decodifica una clave base64 estándar (auxiliar para herramientas/CLI).
///
/// # Errors
/// Si el texto no es base64 válido.
pub fn decode_key_b64(encoded: &str) -> Result<Vec<u8>, base64::DecodeError> {
    BASE64.decode(encoded.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn emite_y_verifica_access_token() {
        let config = Config::default();
        let Ok(keys) = JwtKeys::from_config(&config) else {
            return;
        };
        let Ok((token, ttl)) = keys.issue_access("user-1", "session-1") else {
            return;
        };
        assert!(ttl > 0);
        let claims = keys.verify_access(&token);
        assert!(claims.is_ok());
        if let Ok(claims) = claims {
            assert_eq!(claims.sub, "user-1");
            assert_eq!(claims.sid, "session-1");
        }
        assert!(keys.verify_access("no-es-jwt").is_err());
    }

    #[test]
    fn rechaza_token_firmado_por_otra_clave() {
        let config = Config::default();
        let Ok(first) = JwtKeys::from_config(&config) else {
            return;
        };
        let Ok(second) = JwtKeys::from_config(&config) else {
            return;
        };
        let Ok((token, _)) = first.issue_access("u", "s") else {
            return;
        };
        assert!(second.verify_access(&token).is_err());
    }
}
