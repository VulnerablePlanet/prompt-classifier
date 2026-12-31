//! Cliente HTTP del modo Comunidad con refresco single-flight (D-39/D-41).
//!
//! La red vive en Rust. El transporte es inyectable para pruebas; el cliente
//! real usa `reqwest` con TLS y timeouts acotados. Ningún token se registra en
//! logs ni se devuelve a la UI.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::errors::{AppError, ErrorKind};

use super::tokens::{TokenBundle, TokenStore};
use super::wire::{
    map_api_error, network_error, ApiErrorEnvelope, AuthSessionResponse, LoginRequest,
    LogoutRequest, RefreshRequest, UserResponse,
};

/// URL base de desarrollo si no se configura `PROMPTVAULT_API_BASE_URL`.
pub const DEFAULT_BASE_URL: &str = "http://127.0.0.1:8080";
/// Timeout total por solicitud HTTP.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// Tope defensivo de tamaño de respuesta (16 MiB).
const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpMethod {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl HttpMethod {
    #[must_use]
    fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
        }
    }
}

/// Solicitud de transporte. No implementa `Debug` a propósito: el cuerpo puede
/// contener refresh tokens.
pub struct HttpRequest {
    pub method: HttpMethod,
    pub url: String,
    pub bearer: Option<String>,
    pub body: Option<Vec<u8>>,
}

/// Respuesta cruda de transporte. No implementa `Debug` por el cuerpo.
pub struct HttpResponse {
    pub status: u16,
    pub retry_after: Option<i64>,
    pub body: Vec<u8>,
}

/// Transporte HTTP inyectable.
#[async_trait]
pub trait HttpTransport: Send + Sync {
    /// Ejecuta una solicitud HTTP y devuelve estado, cabecera `Retry-After` y cuerpo.
    ///
    /// # Errors
    /// [`AppError`] de red si no hay conectividad, timeout o respuesta inválida.
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, AppError>;
}

/// Transporte real sobre `reqwest` con `rustls`.
#[derive(Clone)]
pub struct ReqwestTransport {
    client: reqwest::Client,
}

impl ReqwestTransport {
    /// Construye el cliente HTTP con timeout y agente de usuario de la app.
    ///
    /// # Errors
    /// [`AppError`] fatal si no se puede inicializar el cliente TLS.
    pub fn new() -> Result<Self, AppError> {
        let client = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .user_agent(concat!("PromptVault/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|_| {
                AppError::fatal(
                    "internal",
                    "no se pudo inicializar el cliente HTTP del modo comunidad",
                )
            })?;
        Ok(Self { client })
    }
}

impl std::fmt::Debug for ReqwestTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReqwestTransport").finish()
    }
}

#[async_trait]
impl HttpTransport for ReqwestTransport {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, AppError> {
        let method = reqwest::Method::from_bytes(request.method.as_str().as_bytes())
            .map_err(|_| network_error("network.invalid_response"))?;
        let mut builder = self.client.request(method, &request.url);
        if let Some(token) = request.bearer.as_deref() {
            builder = builder.bearer_auth(token);
        }
        if let Some(body) = request.body {
            builder = builder
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(body);
        }
        let response = builder.send().await.map_err(|error| {
            tracing::warn!(
                timeout = error.is_timeout(),
                connect = error.is_connect(),
                "no se pudo completar la solicitud HTTP"
            );
            network_error("network.unreachable")
        })?;

        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(|raw| raw.trim().parse::<i64>().ok())
            .filter(|seconds| *seconds >= 0);

        if let Some(length) = response.content_length() {
            if length > u64::try_from(MAX_RESPONSE_BYTES).unwrap_or(u64::MAX) {
                return Err(network_error("network.invalid_response"));
            }
        }

        let mut response = response;
        let mut body: Vec<u8> = Vec::new();
        loop {
            match response.chunk().await {
                Ok(Some(chunk)) => {
                    if body.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
                        return Err(network_error("network.invalid_response"));
                    }
                    body.extend_from_slice(&chunk);
                }
                Ok(None) => break,
                Err(_) => return Err(network_error("network.unreachable")),
            }
        }

        Ok(HttpResponse {
            status,
            retry_after,
            body,
        })
    }
}

/// Lee la URL base del entorno con fallback de desarrollo.
#[must_use]
pub fn api_base_url_from_env() -> String {
    std::env::var("PROMPTVAULT_API_BASE_URL")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_BASE_URL.to_string())
}

/// Codifica un valor de query string de forma conservadora (RFC 3986).
#[must_use]
pub fn encode_query_component(raw: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push('%');
            let high = usize::from(byte >> 4);
            let low = usize::from(byte & 0x0F);
            if let (Some(high_char), Some(low_char)) = (HEX.get(high), HEX.get(low)) {
                out.push(char::from(*high_char));
                out.push(char::from(*low_char));
            }
        }
    }
    out
}

/// Cliente del API `/v1` con sesión y refresco single-flight.
pub struct ApiClient {
    base_url: String,
    transport: Arc<dyn HttpTransport>,
    tokens: Arc<dyn TokenStore>,
    refresh_lock: tokio::sync::Mutex<()>,
}

impl std::fmt::Debug for ApiClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiClient")
            .field("base_url", &self.base_url)
            .finish_non_exhaustive()
    }
}

impl ApiClient {
    #[must_use]
    pub fn new(
        base_url: impl Into<String>,
        transport: Arc<dyn HttpTransport>,
        tokens: Arc<dyn TokenStore>,
    ) -> Self {
        let raw = base_url.into();
        let trimmed = raw.trim().trim_end_matches('/');
        let base_url = if trimmed.is_empty() {
            DEFAULT_BASE_URL.to_string()
        } else {
            trimmed.to_string()
        };
        Self {
            base_url,
            transport,
            tokens,
            refresh_lock: tokio::sync::Mutex::new(()),
        }
    }

    #[must_use]
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    #[must_use]
    pub fn tokens(&self) -> &Arc<dyn TokenStore> {
        &self.tokens
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    fn encode_body<B: Serialize>(body: &B) -> Result<Vec<u8>, AppError> {
        serde_json::to_vec(body)
            .map_err(|_| AppError::fatal("internal", "no se pudo preparar la solicitud del API"))
    }

    fn parse_json<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, AppError> {
        serde_json::from_slice(bytes).map_err(|_| network_error("network.invalid_response"))
    }

    fn status_outcome(
        response: HttpResponse,
        fallback_not_found: &'static str,
    ) -> Result<Vec<u8>, AppError> {
        if (200..=299).contains(&response.status) {
            return Ok(response.body);
        }
        let envelope = serde_json::from_slice::<ApiErrorEnvelope>(&response.body).ok();
        Err(map_api_error(
            response.status,
            envelope.as_ref(),
            fallback_not_found,
            response.retry_after,
        ))
    }

    async fn send_public_raw(
        &self,
        method: HttpMethod,
        path: &str,
        body: Option<Vec<u8>>,
        fallback_not_found: &'static str,
    ) -> Result<Vec<u8>, AppError> {
        let response = self
            .transport
            .send(HttpRequest {
                method,
                url: self.url(path),
                bearer: None,
                body,
            })
            .await?;
        Self::status_outcome(response, fallback_not_found)
    }

    async fn send_authed_raw(
        &self,
        method: HttpMethod,
        path: &str,
        body: Option<Vec<u8>>,
        fallback_not_found: &'static str,
    ) -> Result<Vec<u8>, AppError> {
        let Some(bundle) = self.tokens.load().await? else {
            return Err(AppError::unauthorized(
                "auth.unauthorized",
                "debes iniciar sesión para continuar",
            ));
        };

        let first = self
            .transport
            .send(HttpRequest {
                method,
                url: self.url(path),
                bearer: Some(bundle.access_token.clone()),
                body: body.clone(),
            })
            .await?;
        if first.status != 401 {
            return Self::status_outcome(first, fallback_not_found);
        }

        let refreshed = self.refresh_tokens(&bundle.access_token).await?;
        let retry = self
            .transport
            .send(HttpRequest {
                method,
                url: self.url(path),
                bearer: Some(refreshed.access_token),
                body,
            })
            .await?;
        if retry.status == 401 {
            let _ = self.tokens.clear().await;
            return Err(AppError::unauthorized(
                "auth.unauthorized",
                "la sesión no es válida; inicia sesión de nuevo",
            ));
        }
        Self::status_outcome(retry, fallback_not_found)
    }

    /// Refresca la sesión una sola vez entre solicitudes concurrentes.
    ///
    /// Si el refresh fue rotado y la red falló antes de confirmar, se reintenta
    /// una vez; si el servidor rechaza el refresh, se borran los tokens locales
    /// para forzar un login limpio (D-41).
    async fn refresh_tokens(&self, failed_access_token: &str) -> Result<TokenBundle, AppError> {
        let _guard = self.refresh_lock.lock().await;
        let Some(current) = self.tokens.load().await? else {
            return Err(AppError::unauthorized(
                "auth.invalid_refresh",
                "la sesión expiró; inicia sesión de nuevo",
            ));
        };
        if current.access_token != failed_access_token {
            // Otro request ya rotó la sesión mientras esperábamos el mutex.
            return Ok(current);
        }

        let body = Self::encode_body(&RefreshRequest {
            refresh_token: current.refresh_token.clone(),
        })?;
        let path = "/v1/auth/refresh";
        let first = self
            .send_public_raw(
                HttpMethod::Post,
                path,
                Some(body.clone()),
                "auth.invalid_refresh",
            )
            .await;
        let outcome = match first {
            Ok(bytes) => Ok(bytes),
            Err(error) if error.kind == ErrorKind::Network => {
                self.send_public_raw(HttpMethod::Post, path, Some(body), "auth.invalid_refresh")
                    .await
            }
            Err(error) => Err(error),
        };

        match outcome {
            Ok(bytes) => {
                let session: AuthSessionResponse = Self::parse_json(&bytes)?;
                let bundle = TokenBundle {
                    access_token: session.access_token,
                    refresh_token: session.refresh_token,
                };
                self.tokens.save(&bundle).await?;
                Ok(bundle)
            }
            Err(error) if error.kind == ErrorKind::Unauthorized => {
                let _ = self.tokens.clear().await;
                Err(AppError::unauthorized(
                    "auth.invalid_refresh",
                    "la sesión expiró; inicia sesión de nuevo",
                ))
            }
            Err(error) => Err(error),
        }
    }

    // ── Sesión: login, refresh y logout ──────────────────────────────────

    /// Inicia sesión, guarda el par de tokens en el almacén seguro y devuelve
    /// solo el perfil público del usuario.
    ///
    /// # Errors
    /// [`AppError`] de validación/credenciales/red/almacén seguro.
    pub async fn login(&self, email: &str, password: &str) -> Result<UserResponse, AppError> {
        let request = LoginRequest {
            email: email.to_string(),
            password: password.to_string(),
        };
        let session: AuthSessionResponse = self
            .post_public_json("/v1/auth/login", &request, "auth.invalid_credentials")
            .await?;
        let bundle = TokenBundle {
            access_token: session.access_token,
            refresh_token: session.refresh_token,
        };
        self.tokens.save(&bundle).await?;
        Ok(session.user)
    }

    /// Fuerza la rotación de la sesión actual (single-flight).
    ///
    /// # Errors
    /// [`AppError`] `auth.invalid_refresh` si no hay sesión o el refresh falla.
    pub async fn refresh_session(&self) -> Result<(), AppError> {
        let Some(bundle) = self.tokens.load().await? else {
            return Err(AppError::unauthorized(
                "auth.invalid_refresh",
                "la sesión expiró; inicia sesión de nuevo",
            ));
        };
        self.refresh_tokens(&bundle.access_token).await?;
        Ok(())
    }

    /// Intenta revocar la sesión en el servidor y SIEMPRE limpia los tokens
    /// locales (D-41): un fallo de red nunca deja la sesión viva en el equipo.
    ///
    /// # Errors
    /// [`AppError`] solo si el almacén seguro no se puede limpiar.
    pub async fn logout(&self) -> Result<(), AppError> {
        if let Some(bundle) = self.tokens.load().await? {
            let body = Self::encode_body(&LogoutRequest {
                refresh_token: bundle.refresh_token,
            })?;
            if let Err(error) = self
                .send_authed_raw(
                    HttpMethod::Post,
                    "/v1/auth/logout",
                    Some(body),
                    "auth.unauthorized",
                )
                .await
            {
                tracing::warn!(code = %error.code, "no se pudo revocar la sesión remota");
            }
        }
        self.tokens.clear().await?;
        Ok(())
    }

    /// `GET` público que devuelve JSON (catálogo comunitario).
    ///
    /// # Errors
    /// [`AppError`] mapeado del estado HTTP, de red o de parseo.
    pub async fn get_public_json<T: DeserializeOwned>(
        &self,
        path: &str,
        fallback_not_found: &'static str,
    ) -> Result<T, AppError> {
        let bytes = self
            .send_public_raw(HttpMethod::Get, path, None, fallback_not_found)
            .await?;
        Self::parse_json(&bytes)
    }

    /// `GET` público que envía la sesión si la hay, para recibir también las
    /// marcas de la cuenta. Donde el almacén seguro no existe (p. ej. Android)
    /// se consulta como visita anónima: explorar no exige cuenta.
    ///
    /// # Errors
    /// [`AppError`] mapeado del estado HTTP, de red o de parseo.
    pub async fn get_optional_json<T: DeserializeOwned>(
        &self,
        path: &str,
        fallback_not_found: &'static str,
    ) -> Result<T, AppError> {
        if matches!(self.tokens.load().await, Ok(Some(_))) {
            self.get_authed_json(path, fallback_not_found).await
        } else {
            self.get_public_json(path, fallback_not_found).await
        }
    }

    // ── Operaciones sin sesión ────────────────────────────────────────────

    /// `POST` público que no devuelve cuerpo (202/204).
    ///
    /// # Errors
    /// [`AppError`] mapeado del estado HTTP o de red.
    pub async fn post_public_empty<B: Serialize>(
        &self,
        path: &str,
        body: &B,
        fallback_not_found: &'static str,
    ) -> Result<(), AppError> {
        let body = Self::encode_body(body)?;
        self.send_public_raw(HttpMethod::Post, path, Some(body), fallback_not_found)
            .await?;
        Ok(())
    }

    /// `POST` público que devuelve JSON.
    ///
    /// # Errors
    /// [`AppError`] mapeado del estado HTTP, de red o de parseo.
    pub async fn post_public_json<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
        fallback_not_found: &'static str,
    ) -> Result<T, AppError> {
        let body = Self::encode_body(body)?;
        let bytes = self
            .send_public_raw(HttpMethod::Post, path, Some(body), fallback_not_found)
            .await?;
        Self::parse_json(&bytes)
    }

    // ── Operaciones autenticadas ──────────────────────────────────────────

    /// `GET` autenticado que devuelve JSON.
    ///
    /// # Errors
    /// [`AppError`] mapeado del estado HTTP, de red o de parseo.
    pub async fn get_authed_json<T: DeserializeOwned>(
        &self,
        path: &str,
        fallback_not_found: &'static str,
    ) -> Result<T, AppError> {
        let bytes = self
            .send_authed_raw(HttpMethod::Get, path, None, fallback_not_found)
            .await?;
        Self::parse_json(&bytes)
    }

    /// `POST` autenticado con cuerpo JSON que devuelve JSON.
    ///
    /// # Errors
    /// [`AppError`] mapeado del estado HTTP, de red o de parseo.
    pub async fn post_authed_json<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
        fallback_not_found: &'static str,
    ) -> Result<T, AppError> {
        let body = Self::encode_body(body)?;
        let bytes = self
            .send_authed_raw(HttpMethod::Post, path, Some(body), fallback_not_found)
            .await?;
        Self::parse_json(&bytes)
    }

    /// `POST` autenticado sin cuerpo que devuelve JSON.
    ///
    /// # Errors
    /// [`AppError`] mapeado del estado HTTP, de red o de parseo.
    pub async fn post_authed_json_no_body<T: DeserializeOwned>(
        &self,
        path: &str,
        fallback_not_found: &'static str,
    ) -> Result<T, AppError> {
        let bytes = self
            .send_authed_raw(HttpMethod::Post, path, None, fallback_not_found)
            .await?;
        Self::parse_json(&bytes)
    }

    /// `POST` autenticado con cuerpo que no devuelve contenido.
    ///
    /// # Errors
    /// [`AppError`] mapeado del estado HTTP o de red.
    pub async fn post_authed_empty<B: Serialize>(
        &self,
        path: &str,
        body: &B,
        fallback_not_found: &'static str,
    ) -> Result<(), AppError> {
        let body = Self::encode_body(body)?;
        self.send_authed_raw(HttpMethod::Post, path, Some(body), fallback_not_found)
            .await?;
        Ok(())
    }

    /// `PUT` (activar) o `DELETE` (desactivar) autenticado que devuelve JSON.
    ///
    /// # Errors
    /// [`AppError`] mapeado del estado HTTP, de red o de parseo.
    pub async fn toggle_authed_json<T: DeserializeOwned>(
        &self,
        path: &str,
        active: bool,
        fallback_not_found: &'static str,
    ) -> Result<T, AppError> {
        let method = if active {
            HttpMethod::Put
        } else {
            HttpMethod::Delete
        };
        let bytes = self
            .send_authed_raw(method, path, None, fallback_not_found)
            .await?;
        Self::parse_json(&bytes)
    }

    /// `PATCH` autenticado con cuerpo JSON que devuelve JSON.
    ///
    /// # Errors
    /// [`AppError`] mapeado del estado HTTP, de red o de parseo.
    pub async fn patch_authed_json<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
        fallback_not_found: &'static str,
    ) -> Result<T, AppError> {
        let body = Self::encode_body(body)?;
        let bytes = self
            .send_authed_raw(HttpMethod::Patch, path, Some(body), fallback_not_found)
            .await?;
        Self::parse_json(&bytes)
    }

    /// `DELETE` autenticado que no devuelve contenido.
    ///
    /// # Errors
    /// [`AppError`] mapeado del estado HTTP o de red.
    pub async fn delete_authed_empty(
        &self,
        path: &str,
        fallback_not_found: &'static str,
    ) -> Result<(), AppError> {
        self.send_authed_raw(HttpMethod::Delete, path, None, fallback_not_found)
            .await?;
        Ok(())
    }

    /// `POST` autenticado de sincronización (push) que devuelve JSON.
    ///
    /// # Errors
    /// [`AppError`] mapeado del estado HTTP, de red o de parseo.
    pub async fn sync_push<B: Serialize, T: DeserializeOwned>(
        &self,
        body: &B,
    ) -> Result<T, AppError> {
        self.post_authed_json("/v1/sync/push", body, "service.unavailable")
            .await
    }

    /// `GET` autenticado de sincronización (pull) que devuelve JSON.
    ///
    /// # Errors
    /// [`AppError`] mapeado del estado HTTP, de red o de parseo.
    pub async fn sync_pull<T: DeserializeOwned>(
        &self,
        cursor: Option<&str>,
        limit: i64,
    ) -> Result<T, AppError> {
        let mut query: Vec<String> = Vec::new();
        if let Some(raw) = cursor.filter(|value| !value.is_empty()) {
            query.push(format!("cursor={}", encode_query_component(raw)));
        }
        query.push(format!("limit={limit}"));
        let path = format!("/v1/sync/pull?{}", query.join("&"));
        self.get_authed_json(&path, "service.unavailable").await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codifica_query_de_forma_segura() {
        assert_eq!(encode_query_component("hola mundo"), "hola%20mundo");
        assert_eq!(encode_query_component("a/b?c=d&e"), "a%2Fb%3Fc%3Dd%26e");
        assert_eq!(encode_query_component("á"), "%C3%A1");
    }
}
