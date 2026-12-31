//! Servicio del modo Comunidad: auth, cuenta y catálogo (D-39/D-41/D-43).
//!
//! Toda la lógica de red y de tokens vive acá y en [`super::http::ApiClient`].
//! Los métodos públicos devuelven solo DTOs seguros: nunca tokens, contraseñas
//! ni payloads de sincronización.

use std::sync::Arc;

use serde_json::Value;

use crate::errors::AppError;

use super::dto::{
    AccountExportDto, CommunityCollection, CommunityCollectionPageDto, CommunityCollectionQuery,
    CommunityListQuery, CommunityMark, CommunityMarksDto, CommunityPromptDto,
    CommunityPromptPageDto, CommunitySessionStatusDto, CopyCommunityPromptInput,
    ForgotPasswordInput, LoginInput, PublishCommunityPromptInput, RegisterInput,
    ReportCommunityPromptInput, ReportCreatedDto, ResetPasswordInput, SessionDto,
    SetCommunityMarkInput, UpdateCommunityPromptInput, UserDto, VerifyEmailInput,
};
use super::http::{encode_query_component, ApiClient, HttpTransport, ReqwestTransport};
use super::tokens::TokenStore;
use super::validation::{
    normalize_email, validate_body, validate_category, validate_client_event_id, validate_license,
    validate_opaque_token, validate_password, validate_report_detail, validate_report_reason,
    validate_tags, validate_title, validate_ulid, validate_version_number, MAX_NAME_CHARS,
    MAX_QUERY_CHARS, MAX_TAG_LEN,
};
use super::wire::{
    CommunityCollectionPageResponse, CommunityMarksResponse, CommunityPromptPageResponse,
    CommunityPromptResponse, CopyRequest, ForgotPasswordRequest, PatchRequest, PublishRequest,
    RegisterRequest, ReportCreatedResponse, ReportRequest, ResetPasswordRequest, SessionResponse,
    UserResponse, VerifyEmailRequest,
};
use crate::domain::sync::SyncEntityType;

/// Cliente de operaciones de cuenta y catálogo comunitario.
#[derive(Clone)]
pub struct CommunityService {
    client: Arc<ApiClient>,
}

impl std::fmt::Debug for CommunityService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommunityService").finish_non_exhaustive()
    }
}

impl CommunityService {
    /// Construye el servicio con el transporte real `reqwest` y el almacén de
    /// tokens indicado.
    ///
    /// # Errors
    /// [`AppError`] fatal si el cliente HTTP no se puede inicializar.
    pub fn production(base_url: String, tokens: Arc<dyn TokenStore>) -> Result<Self, AppError> {
        let transport: Arc<dyn HttpTransport> = Arc::new(ReqwestTransport::new()?);
        Ok(Self::with_transport(base_url, transport, tokens))
    }

    /// Construye el servicio con un transporte inyectado (pruebas).
    #[must_use]
    pub fn with_transport(
        base_url: String,
        transport: Arc<dyn HttpTransport>,
        tokens: Arc<dyn TokenStore>,
    ) -> Self {
        Self {
            client: Arc::new(ApiClient::new(base_url, transport, tokens)),
        }
    }

    /// Construye el servicio sobre un cliente ya armado.
    #[must_use]
    pub fn from_client(client: Arc<ApiClient>) -> Self {
        Self { client }
    }

    /// Cliente compartido para el motor de sincronización.
    #[must_use]
    pub fn client(&self) -> Arc<ApiClient> {
        Arc::clone(&self.client)
    }

    // ── Sesión ────────────────────────────────────────────────────────────

    /// Estado visible de sesión: solo si hay tokens guardados (D-39).
    ///
    /// # Errors
    /// [`AppError`] de almacén seguro si la lectura falla.
    pub async fn session_status(&self) -> Result<CommunitySessionStatusDto, AppError> {
        let authenticated = self.client.tokens().load().await?.is_some();
        Ok(CommunitySessionStatusDto { authenticated })
    }

    /// Registra una cuenta validando email y contraseña antes de enviar.
    ///
    /// # Errors
    /// [`AppError`] `validation.email`, `validation.password`, `rate_limited` o red.
    pub async fn register(&self, input: RegisterInput) -> Result<(), AppError> {
        let email = normalize_email(&input.email)?;
        validate_password(&input.password)?;
        self.client
            .post_public_empty(
                "/v1/auth/register",
                &RegisterRequest {
                    email,
                    password: input.password,
                },
                "auth.unauthorized",
            )
            .await
    }

    /// Inicia sesión y guarda los tokens únicamente en el almacén seguro.
    ///
    /// # Errors
    /// [`AppError`] de validación, credenciales, bloqueo, red o almacén seguro.
    pub async fn login(&self, input: LoginInput) -> Result<UserDto, AppError> {
        let email = normalize_email(&input.email)?;
        validate_password(&input.password)?;
        let user = self.client.login(&email, &input.password).await?;
        Ok(UserDto::from(user))
    }

    /// Rota la sesión actual usando el refresh token guardado.
    ///
    /// # Errors
    /// [`AppError`] `auth.invalid_refresh` o de red; limpia tokens si el refresh es rechazado.
    pub async fn refresh_session(&self) -> Result<CommunitySessionStatusDto, AppError> {
        self.client.refresh_session().await?;
        Ok(CommunitySessionStatusDto {
            authenticated: true,
        })
    }

    /// Cierra la sesión: revoca en el servidor si se puede y limpia tokens
    /// locales sin tocar los datos ni el outbox.
    ///
    /// # Errors
    /// [`AppError`] de almacén seguro si no se pueden limpiar los tokens.
    pub async fn logout(&self) -> Result<(), AppError> {
        self.client.logout().await
    }

    /// Verifica el email con el token opaco recibido.
    ///
    /// # Errors
    /// [`AppError`] `auth.invalid_token` o del API.
    pub async fn verify_email(&self, input: VerifyEmailInput) -> Result<(), AppError> {
        validate_opaque_token(&input.token)?;
        self.client
            .post_public_empty(
                "/v1/auth/verify-email",
                &VerifyEmailRequest { token: input.token },
                "auth.invalid_token",
            )
            .await
    }

    /// Solicita el correo de recuperación de contraseña.
    ///
    /// # Errors
    /// [`AppError`] `validation.email` o del API.
    pub async fn forgot_password(&self, input: ForgotPasswordInput) -> Result<(), AppError> {
        let email = normalize_email(&input.email)?;
        self.client
            .post_public_empty(
                "/v1/auth/password/forgot",
                &ForgotPasswordRequest { email },
                "auth.invalid_token",
            )
            .await
    }

    /// Restablece la contraseña con token opaco y nueva contraseña validada.
    ///
    /// # Errors
    /// [`AppError`] `auth.invalid_token`, `validation.password` o del API.
    pub async fn reset_password(&self, input: ResetPasswordInput) -> Result<(), AppError> {
        validate_opaque_token(&input.token)?;
        validate_password(&input.password)?;
        self.client
            .post_public_empty(
                "/v1/auth/password/reset",
                &ResetPasswordRequest {
                    token: input.token,
                    password: input.password,
                },
                "auth.invalid_token",
            )
            .await
    }

    // ── Cuenta ────────────────────────────────────────────────────────────

    /// Perfil del usuario autenticado.
    ///
    /// # Errors
    /// [`AppError`] `auth.unauthorized` o de red/API.
    pub async fn me(&self) -> Result<UserDto, AppError> {
        let user: UserResponse = self
            .client
            .get_authed_json("/v1/me", "auth.unauthorized")
            .await?;
        Ok(UserDto::from(user))
    }

    /// Lista las sesiones activas del usuario.
    ///
    /// # Errors
    /// [`AppError`] `auth.unauthorized` o de red/API.
    pub async fn sessions(&self) -> Result<Vec<SessionDto>, AppError> {
        let sessions: Vec<SessionResponse> = self
            .client
            .get_authed_json("/v1/me/sessions", "auth.unauthorized")
            .await?;
        Ok(sessions.into_iter().map(SessionDto::from).collect())
    }

    /// Exporta los datos de cuenta como JSON descargable (sin tokens ni hashes).
    ///
    /// # Errors
    /// [`AppError`] `auth.unauthorized` o de red/API.
    pub async fn export_account(&self) -> Result<AccountExportDto, AppError> {
        let value: Value = self
            .client
            .post_authed_json_no_body("/v1/me/export", "auth.unauthorized")
            .await?;
        let exported_at = value
            .get("exportedAt")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let payload_json = serde_json::to_string(&value).map_err(|_| {
            AppError::fatal(
                "internal",
                "no se pudo serializar la exportación de la cuenta",
            )
        })?;
        Ok(AccountExportDto {
            exported_at,
            payload_json,
        })
    }

    /// Revoca todas las sesiones (incluida la actual) y limpia los tokens locales.
    ///
    /// # Errors
    /// [`AppError`] `auth.unauthorized`, red o almacén seguro al limpiar.
    pub async fn revoke_all_sessions(&self) -> Result<(), AppError> {
        self.client
            .delete_authed_empty("/v1/me/sessions", "auth.unauthorized")
            .await?;
        self.client.tokens().clear().await
    }

    /// Elimina la cuenta en el servidor y limpia los tokens locales al terminar.
    /// Los datos locales se conservan (modo local-first).
    ///
    /// # Errors
    /// [`AppError`] `auth.unauthorized`, red o almacén seguro al limpiar.
    pub async fn delete_account(&self) -> Result<(), AppError> {
        self.client
            .delete_authed_empty("/v1/me", "auth.unauthorized")
            .await?;
        self.client.tokens().clear().await
    }

    // ── Catálogo comunitario ──────────────────────────────────────────────

    /// Explora o busca prompts publicados con filtros validados.
    ///
    /// # Errors
    /// [`AppError`] `validation.invalid` en filtros o de red/API.
    pub async fn list_prompts(
        &self,
        query: CommunityListQuery,
    ) -> Result<CommunityPromptPageDto, AppError> {
        let q = trimmed_optional(query.q.as_deref(), MAX_QUERY_CHARS, "q")?;
        let category = trimmed_optional(query.category.as_deref(), MAX_NAME_CHARS, "category")?;
        let tag = trimmed_optional(query.tag.as_deref(), MAX_TAG_LEN, "tag")?;
        let sort = match query.sort.as_deref() {
            None => "recent".to_string(),
            Some(value) => {
                if matches!(value, "recent" | "popular" | "stars" | "relevance") {
                    value.to_string()
                } else {
                    return Err(AppError::validation(
                        "validation.invalid",
                        "sort debe ser recent, popular, stars o relevance",
                        Some("sort".to_string()),
                    ));
                }
            }
        };
        let limit = match query.limit.as_ref() {
            None => None,
            Some(raw) => {
                let value = raw.0.parse::<i64>().ok();
                match value {
                    Some(parsed) if (1..=50).contains(&parsed) => Some(parsed),
                    _ => {
                        return Err(AppError::validation(
                            "validation.invalid",
                            "limit debe estar entre 1 y 50",
                            Some("limit".to_string()),
                        ));
                    }
                }
            }
        };
        let cursor = query.cursor.filter(|value| !value.is_empty());

        let mut params: Vec<String> = Vec::new();
        if let Some(value) = q {
            params.push(format!("q={}", encode_query_component(&value)));
        }
        if let Some(value) = category {
            params.push(format!("category={}", encode_query_component(&value)));
        }
        if let Some(value) = tag {
            params.push(format!("tag={}", encode_query_component(&value)));
        }
        params.push(format!("sort={}", encode_query_component(&sort)));
        if let Some(value) = limit {
            params.push(format!("limit={value}"));
        }
        if let Some(value) = cursor {
            params.push(format!("cursor={}", encode_query_component(&value)));
        }
        let path = format!("/v1/community/prompts?{}", params.join("&"));

        let page: CommunityPromptPageResponse = self
            .client
            .get_optional_json(&path, "community.not_found")
            .await?;
        Ok(CommunityPromptPageDto::from(page))
    }

    /// Detalle público de un prompt comunitario publicado.
    ///
    /// # Errors
    /// [`AppError`] `community.not_found` o de red/API.
    pub async fn get_prompt(&self, id: &str) -> Result<CommunityPromptDto, AppError> {
        ensure_community_prompt_id(id)?;
        let path = format!("/v1/community/prompts/{}", encode_query_component(id));
        let prompt: CommunityPromptResponse = self
            .client
            .get_optional_json(&path, "community.not_found")
            .await?;
        Ok(CommunityPromptDto::from(prompt))
    }

    /// Publica un snapshot local (requiere email verificado).
    ///
    /// # Errors
    /// [`AppError`] de validación, `community.already_published`,
    /// `community.publish_quota`, `auth.email_not_verified` o red.
    pub async fn publish_prompt(
        &self,
        input: PublishCommunityPromptInput,
    ) -> Result<CommunityPromptDto, AppError> {
        validate_ulid(&input.local_sync_id, "localSyncId")?;
        let version_number = validate_version_number(&input.version_number.0)?;
        let title = validate_title(&input.title)?;
        let body = validate_body(&input.body)?;
        let tags = validate_tags(&input.tags)?;
        let category = validate_category(input.category.as_deref())?;
        let license = validate_license(&input.license)?;

        let request = PublishRequest {
            local_sync_id: input.local_sync_id,
            version_number,
            title,
            body,
            tags,
            category,
            license,
        };
        let created: CommunityPromptResponse = self
            .client
            .post_authed_json("/v1/community/prompts", &request, "community.not_found")
            .await?;
        Ok(CommunityPromptDto::from(created))
    }

    /// Edita título, tags o licencia de una publicación propia.
    ///
    /// # Errors
    /// [`AppError`] de validación, `community.forbidden`, `community.not_found` o red.
    pub async fn update_prompt(
        &self,
        input: UpdateCommunityPromptInput,
    ) -> Result<CommunityPromptDto, AppError> {
        if input.title.is_none() && input.tags.is_none() && input.license.is_none() {
            return Err(AppError::validation(
                "validation.invalid",
                "indica al menos un campo para actualizar",
                Some("body".to_string()),
            ));
        }
        let title = match input.title.as_deref() {
            Some(raw) => Some(validate_title(raw)?),
            None => None,
        };
        let tags = match input.tags.as_deref() {
            Some(raw) => Some(validate_tags(raw)?),
            None => None,
        };
        let license = match input.license.as_deref() {
            Some(raw) => Some(validate_license(raw)?),
            None => None,
        };
        let request = PatchRequest {
            title,
            tags,
            license,
        };
        // El servidor valida el parche antes de buscar la publicación: un id
        // inválido es `community.not_found`, igual que tras el request.
        ensure_community_prompt_id(&input.id)?;
        let path = format!(
            "/v1/community/prompts/{}",
            encode_query_component(&input.id)
        );
        let updated: CommunityPromptResponse = self
            .client
            .patch_authed_json(&path, &request, "community.not_found")
            .await?;
        Ok(CommunityPromptDto::from(updated))
    }

    /// Retira una publicación propia del catálogo (idempotente).
    ///
    /// # Errors
    /// [`AppError`] `community.forbidden`, `community.not_found` o red.
    pub async fn delete_prompt(&self, id: &str) -> Result<(), AppError> {
        ensure_community_prompt_id(id)?;
        let path = format!("/v1/community/prompts/{}", encode_query_component(id));
        self.client
            .delete_authed_empty(&path, "community.not_found")
            .await
    }

    /// Registra una copia idempotente de un prompt comunitario.
    ///
    /// # Errors
    /// [`AppError`] de validación, `community.not_found`, `auth.unauthorized` o red.
    pub async fn copy_prompt(&self, input: CopyCommunityPromptInput) -> Result<(), AppError> {
        let client_event_id = validate_client_event_id(&input.client_event_id)?;
        ensure_community_prompt_id(&input.id)?;
        let path = format!(
            "/v1/community/prompts/{}/copy",
            encode_query_component(&input.id)
        );
        self.client
            .post_authed_empty(
                &path,
                &CopyRequest { client_event_id },
                "community.not_found",
            )
            .await
    }

    /// Pone o quita un guardado o una estrella (idempotente).
    ///
    /// # Errors
    /// [`AppError`] `community.not_found`, `auth.unauthorized`,
    /// `auth.email_not_verified` (estrella) o de red.
    pub async fn set_mark(
        &self,
        input: SetCommunityMarkInput,
    ) -> Result<CommunityMarksDto, AppError> {
        ensure_community_prompt_id(&input.id)?;
        let segment = match input.mark {
            CommunityMark::Save => "save",
            CommunityMark::Star => "star",
        };
        let path = format!("/v1/community/prompts/{}/{segment}", input.id);
        let marks: CommunityMarksResponse = self
            .client
            .toggle_authed_json(&path, input.active, "community.not_found")
            .await?;
        Ok(CommunityMarksDto::from(marks))
    }

    /// Lista las publicaciones, los guardados o las estrellas de la cuenta.
    ///
    /// # Errors
    /// [`AppError`] `auth.unauthorized`, `validation.invalid` o de red.
    pub async fn list_collection(
        &self,
        query: CommunityCollectionQuery,
    ) -> Result<CommunityCollectionPageDto, AppError> {
        let segment = match query.collection {
            CommunityCollection::Published => "published",
            CommunityCollection::Saved => "saved",
            CommunityCollection::Starred => "starred",
        };
        let mut path = format!("/v1/me/community/{segment}");
        if let Some(cursor) = query.cursor.filter(|value| !value.is_empty()) {
            path.push_str("?cursor=");
            path.push_str(&encode_query_component(&cursor));
        }
        let page: CommunityCollectionPageResponse = self
            .client
            .get_authed_json(&path, "community.not_found")
            .await?;
        Ok(CommunityCollectionPageDto::from(page))
    }

    /// Reporta un prompt comunitario (requiere email verificado).
    ///
    /// # Errors
    /// [`AppError`] de validación, `reports.target_not_found`, `auth.email_not_verified` o red.
    pub async fn report_prompt(
        &self,
        input: ReportCommunityPromptInput,
    ) -> Result<ReportCreatedDto, AppError> {
        // Mismo orden que el servidor: primero el objetivo, luego el motivo.
        if !SyncEntityType::is_valid_ulid(&input.community_prompt_id) {
            return Err(AppError::not_found(
                "reports.target_not_found",
                "el prompt comunitario no existe o ya fue retirado",
            ));
        }
        let reason = validate_report_reason(&input.reason)?;
        let detail = validate_report_detail(input.detail.as_deref())?;
        let request = ReportRequest {
            community_prompt_id: input.community_prompt_id,
            reason,
            detail,
        };
        let created: ReportCreatedResponse = self
            .client
            .post_authed_json("/v1/reports", &request, "reports.target_not_found")
            .await?;
        Ok(ReportCreatedDto::from(created))
    }
}

fn ensure_community_prompt_id(id: &str) -> Result<(), AppError> {
    if SyncEntityType::is_valid_ulid(id) {
        Ok(())
    } else {
        Err(AppError::not_found(
            "community.not_found",
            "prompt comunitario no encontrado",
        ))
    }
}

fn trimmed_optional(
    raw: Option<&str>,
    max_chars: usize,
    field: &'static str,
) -> Result<Option<String>, AppError> {
    let Some(value) = raw else {
        return Ok(None);
    };
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > max_chars {
        return Err(AppError::validation(
            "validation.invalid",
            format!("{field} supera el máximo de {max_chars} caracteres"),
            Some(field.to_string()),
        ));
    }
    Ok(Some(trimmed.to_string()))
}
