//! Pruebas de integración del cliente del modo Comunidad (D-39/D-41/D-43).
//!
//! Usan un transporte HTTP falso y el almacén en memoria: nunca tocan la red
//! real ni el llavero del sistema operativo.

#![cfg(feature = "community")]

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use promptvault_lib::community::dto::{
    CommunityListQuery, CopyCommunityPromptInput, ForgotPasswordInput, LoginInput,
    PublishCommunityPromptInput, RegisterInput, ReportCommunityPromptInput, ResetPasswordInput,
    UpdateCommunityPromptInput, VerifyEmailInput,
};
use promptvault_lib::community::http::{
    ApiClient, HttpMethod, HttpRequest, HttpResponse, HttpTransport,
};
use promptvault_lib::community::service::CommunityService;
use promptvault_lib::community::tokens::MemoryTokenStore;
use promptvault_lib::dto::IdString;
use promptvault_lib::errors::{AppError, ErrorKind};
use serde_json::{json, Value};
use tokio::sync::Barrier;

#[derive(Debug, Clone)]
struct Recorded {
    method: HttpMethod,
    url: String,
    bearer: Option<String>,
    body: Option<String>,
}

struct QueueTransport {
    responses: Mutex<VecDeque<Result<HttpResponse, AppError>>>,
    requests: Mutex<Vec<Recorded>>,
}

impl QueueTransport {
    fn new(responses: Vec<Result<HttpResponse, AppError>>) -> Arc<Self> {
        Arc::new(Self {
            responses: Mutex::new(responses.into()),
            requests: Mutex::new(Vec::new()),
        })
    }

    fn requests(&self) -> Vec<Recorded> {
        self.requests.lock().expect("lock requests").clone()
    }
}

#[async_trait]
impl HttpTransport for QueueTransport {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, AppError> {
        self.requests.lock().expect("lock requests").push(Recorded {
            method: request.method,
            url: request.url,
            bearer: request.bearer,
            body: request
                .body
                .map(|bytes| String::from_utf8_lossy(&bytes).to_string()),
        });
        self.responses
            .lock()
            .expect("lock responses")
            .pop_front()
            .unwrap_or_else(|| Err(AppError::network("network.unreachable", "cola vacía")))
    }
}

fn respond(status: u16, body: Value) -> Result<HttpResponse, AppError> {
    Ok(HttpResponse {
        status,
        retry_after: None,
        body: serde_json::to_vec(&body).expect("serializar respuesta"),
    })
}

fn empty(status: u16) -> Result<HttpResponse, AppError> {
    Ok(HttpResponse {
        status,
        retry_after: None,
        body: Vec::new(),
    })
}

fn api_error(status: u16, code: &str, message: &str) -> Result<HttpResponse, AppError> {
    respond(
        status,
        json!({ "error": { "code": code, "message": message } }),
    )
}

fn user_json() -> Value {
    json!({
        "id": "01ARZ3NDEKTSV4RRFFQ69G5FAV",
        "email": "ana@example.com",
        "emailVerified": true,
        "createdAt": "2026-01-01T00:00:00Z"
    })
}

fn session_json(access: &str, refresh: &str) -> Value {
    json!({
        "accessToken": access,
        "refreshToken": refresh,
        "expiresIn": 900,
        "user": user_json()
    })
}

fn service(
    responses: Vec<Result<HttpResponse, AppError>>,
) -> (CommunityService, Arc<QueueTransport>, Arc<MemoryTokenStore>) {
    let transport = QueueTransport::new(responses);
    let store = Arc::new(MemoryTokenStore::new());
    let service = CommunityService::with_transport(
        "https://api.promptvault.test/".to_string(),
        transport.clone(),
        store.clone(),
    );
    (service, transport, store)
}

async fn seed_session(store: &Arc<MemoryTokenStore>) {
    // Transporte aparte: la sesión inicial no ensucia el registro de la prueba.
    let seed_transport = QueueTransport::new(vec![respond(
        200,
        session_json("old-access", "old-refresh"),
    )]);
    let client = ApiClient::new(
        "https://api.promptvault.test",
        seed_transport,
        store.clone(),
    );
    client
        .login("ana@example.com", "ClaveSegura123!")
        .await
        .expect("sembrar sesión");
}

// ── Auth y validación ───────────────────────────────────────────────────────

#[tokio::test]
async fn registro_valida_antes_de_enviar_y_normaliza_solo_el_email() {
    let (svc, transport, _store) = service(vec![empty(202)]);

    let invalid = svc
        .register(RegisterInput {
            email: "no-es-email".to_string(),
            password: "ClaveSegura123!".to_string(),
        })
        .await
        .expect_err("email inválido");
    assert_eq!(invalid.code, "validation.email");
    assert_eq!(invalid.field.as_deref(), Some("email"));
    assert!(transport.requests().is_empty());

    let weak = svc
        .register(RegisterInput {
            email: "Ana@Example.com".to_string(),
            password: "password123!".to_string(),
        })
        .await
        .expect_err("contraseña común");
    assert_eq!(weak.code, "validation.password");
    assert_eq!(weak.field.as_deref(), Some("password"));
    assert!(transport.requests().is_empty());

    let password = "  ClaveSegura123!  ".to_string();
    svc.register(RegisterInput {
        email: "  Ana@Example.com".to_string(),
        password: password.clone(),
    })
    .await
    .expect_err("email con espacios no es válido");
    assert!(transport.requests().is_empty());

    svc.register(RegisterInput {
        email: "Ana@Example.com".to_string(),
        password: password.clone(),
    })
    .await
    .expect("registro válido");

    let requests = transport.requests();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request.method, HttpMethod::Post);
    assert_eq!(request.url, "https://api.promptvault.test/v1/auth/register");
    assert_eq!(request.bearer, None);
    let body: Value = serde_json::from_str(request.body.as_deref().expect("cuerpo")).expect("JSON");
    assert_eq!(body["email"], "ana@example.com");
    assert_eq!(body["password"], password, "la contraseña no se recorta");
}

#[tokio::test]
async fn login_guarda_tokens_en_almacen_seguro_y_devuelve_solo_perfil() {
    let (svc, transport, store) =
        service(vec![respond(200, session_json("access-1", "refresh-1"))]);

    let user = svc
        .login(LoginInput {
            email: "Ana@Example.com".to_string(),
            password: "ClaveSegura123!".to_string(),
        })
        .await
        .expect("login");

    assert_eq!(user.email, "ana@example.com");
    let serialized = serde_json::to_string(&user).expect("serializar perfil");
    assert!(!serialized.contains("access-1"));
    assert!(!serialized.contains("refresh-1"));
    assert!(store.peek().await.is_some());
    assert!(svc.session_status().await.expect("estado").authenticated);

    let requests = transport.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests[0].url,
        "https://api.promptvault.test/v1/auth/login"
    );
    let body: Value =
        serde_json::from_str(requests[0].body.as_deref().expect("cuerpo")).expect("JSON");
    assert_eq!(body["email"], "ana@example.com");
    let rendered = format!("{:?}", store.peek().await.expect("sesión"));
    assert!(!rendered.contains("access-1"));
    assert!(!rendered.contains("refresh-1"));
}

#[tokio::test]
async fn errores_del_api_se_mapean_a_codigos_kind_y_retry_after() {
    let (svc, _transport, _store) = service(vec![
        respond(
            429,
            json!({ "error": { "code": "rate_limited", "message": "demasiadas solicitudes" } }),
        ),
        api_error(429, "auth.locked", "bloqueado"),
        api_error(401, "auth.invalid_credentials", "incorrecto"),
        api_error(403, "auth.email_not_verified", "verifica tu email"),
    ]);

    let limited = svc
        .login(LoginInput {
            email: "ana@example.com".to_string(),
            password: "ClaveSegura123!".to_string(),
        })
        .await
        .expect_err("429");
    assert_eq!(limited.kind, ErrorKind::RateLimited);
    assert_eq!(limited.code, "rate_limited");

    let locked = svc
        .login(LoginInput {
            email: "ana@example.com".to_string(),
            password: "ClaveSegura123!".to_string(),
        })
        .await
        .expect_err("bloqueo");
    assert_eq!(locked.kind, ErrorKind::RateLimited);
    assert_eq!(locked.code, "auth.locked");

    let invalid = svc
        .login(LoginInput {
            email: "ana@example.com".to_string(),
            password: "ClaveSegura123!".to_string(),
        })
        .await
        .expect_err("credenciales");
    assert_eq!(invalid.kind, ErrorKind::Unauthorized);
    assert_eq!(invalid.code, "auth.invalid_credentials");

    let unverified = svc
        .login(LoginInput {
            email: "ana@example.com".to_string(),
            password: "ClaveSegura123!".to_string(),
        })
        .await
        .expect_err("sin verificar");
    assert_eq!(unverified.kind, ErrorKind::Unauthorized);
    assert_eq!(unverified.code, "auth.email_not_verified");
}

#[tokio::test]
async fn retry_after_se_convierte_en_kind_rate_limited_con_segundos() {
    let transport = QueueTransport::new(vec![Ok(HttpResponse {
        status: 429,
        retry_after: Some(42),
        body: serde_json::to_vec(&json!({
            "error": { "code": "rate_limited", "message": "demasiadas solicitudes" }
        }))
        .expect("JSON"),
    })]);
    let store = Arc::new(MemoryTokenStore::new());
    let svc = CommunityService::with_transport(
        "https://api.promptvault.test".to_string(),
        transport,
        store,
    );
    let error = svc
        .login(LoginInput {
            email: "ana@example.com".to_string(),
            password: "ClaveSegura123!".to_string(),
        })
        .await
        .expect_err("rate limit");
    assert_eq!(error.kind, ErrorKind::RateLimited);
    assert!(error.message.contains("42"));
}

#[tokio::test]
async fn verifica_recupera_y_restablece_contraseña_con_validación() {
    let (svc, transport, store) = service(vec![empty(204), empty(202), empty(204), empty(204)]);

    svc.verify_email(VerifyEmailInput {
        token: "token-opaco".to_string(),
    })
    .await
    .expect("verificar");
    svc.forgot_password(ForgotPasswordInput {
        email: "Ana@Example.com".to_string(),
    })
    .await
    .expect("forgot");
    svc.reset_password(ResetPasswordInput {
        token: "token-reset".to_string(),
        password: "NuevaClave123!".to_string(),
    })
    .await
    .expect("reset");
    svc.logout().await.expect("logout sin sesión");

    let requests = transport.requests();
    assert_eq!(requests.len(), 3, "logout sin tokens no llama al API");
    assert_eq!(
        requests[0].url,
        "https://api.promptvault.test/v1/auth/verify-email"
    );
    assert_eq!(
        requests[1].url,
        "https://api.promptvault.test/v1/auth/password/forgot"
    );
    assert_eq!(
        requests[2].url,
        "https://api.promptvault.test/v1/auth/password/reset"
    );
    let forgot: Value =
        serde_json::from_str(requests[1].body.as_deref().expect("cuerpo")).expect("JSON");
    assert_eq!(forgot["email"], "ana@example.com");
    let reset: Value =
        serde_json::from_str(requests[2].body.as_deref().expect("cuerpo")).expect("JSON");
    assert_eq!(reset["token"], "token-reset");
    assert_eq!(reset["password"], "NuevaClave123!");
    assert!(store.peek().await.is_none());

    let bad = svc
        .reset_password(ResetPasswordInput {
            token: "token-reset".to_string(),
            password: "corta".to_string(),
        })
        .await
        .expect_err("contraseña débil");
    assert_eq!(bad.code, "validation.password");
}

// ── Refresco, single-flight y logout ────────────────────────────────────────

#[tokio::test]
async fn con_401_refresca_rota_y_reintenta_la_solicitud_original_una_vez() {
    let (svc, transport, store) = service(vec![]);
    seed_session(&store).await;
    transport.responses.lock().expect("lock").extend([
        api_error(401, "auth.unauthorized", "caducado"),
        respond(200, session_json("new-access", "new-refresh")),
        respond(200, user_json()),
    ]);

    let user = svc.me().await.expect("me tras refresco");
    assert_eq!(user.email, "ana@example.com");

    let requests = transport.requests();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[0].url, "https://api.promptvault.test/v1/me");
    assert_eq!(requests[0].bearer.as_deref(), Some("old-access"));
    assert_eq!(
        requests[1].url,
        "https://api.promptvault.test/v1/auth/refresh"
    );
    assert_eq!(requests[1].bearer, None);
    let refresh_body: Value =
        serde_json::from_str(requests[1].body.as_deref().expect("cuerpo")).expect("JSON");
    assert_eq!(refresh_body["refreshToken"], "old-refresh");
    assert_eq!(requests[2].url, "https://api.promptvault.test/v1/me");
    assert_eq!(requests[2].bearer.as_deref(), Some("new-access"));
    assert!(requests[2].body.is_none());
    let status = store.peek().await.expect("sesión rotada");
    let rendered = format!("{status:?}");
    assert!(rendered.contains("redacted"));
    assert!(!rendered.contains("new-access"));
}

#[tokio::test]
async fn el_refresco_que_falla_por_red_se_reintenta_una_vez() {
    let (svc, transport, store) = service(vec![]);
    seed_session(&store).await;
    transport.responses.lock().expect("lock").extend([
        api_error(401, "auth.unauthorized", "caducado"),
        Err(AppError::network("network.unreachable", "sin red")),
        respond(200, session_json("new-access", "new-refresh")),
        respond(200, user_json()),
    ]);

    svc.me().await.expect("me con reintento de red");

    let refresh_calls = transport
        .requests()
        .iter()
        .filter(|request| request.url.ends_with("/v1/auth/refresh"))
        .count();
    assert_eq!(refresh_calls, 2);
}

#[tokio::test]
async fn el_refresco_rechazado_limpia_tokens_y_pide_login() {
    let (svc, transport, store) = service(vec![]);
    seed_session(&store).await;
    transport.responses.lock().expect("lock").extend([
        api_error(401, "auth.unauthorized", "caducado"),
        api_error(401, "auth.invalid_refresh", "refresh inválido"),
    ]);

    let error = svc.me().await.expect_err("refresh rechazado");
    assert_eq!(error.code, "auth.invalid_refresh");
    assert_eq!(error.kind, ErrorKind::Unauthorized);
    assert!(store.peek().await.is_none());
    assert!(!svc.session_status().await.expect("estado").authenticated);
}

#[tokio::test]
async fn dos_solicitudes_concurrentes_comparten_un_solo_refresco() {
    struct RaceTransport {
        requests: Mutex<Vec<Recorded>>,
        refresh_calls: AtomicUsize,
        barrier: Barrier,
    }

    #[async_trait]
    impl HttpTransport for RaceTransport {
        async fn send(&self, request: HttpRequest) -> Result<HttpResponse, AppError> {
            self.requests.lock().expect("lock").push(Recorded {
                method: request.method,
                url: request.url.clone(),
                bearer: request.bearer.clone(),
                body: request
                    .body
                    .map(|bytes| String::from_utf8_lossy(&bytes).to_string()),
            });
            if request.url.ends_with("/v1/auth/refresh") {
                self.refresh_calls.fetch_add(1, Ordering::SeqCst);
                return respond(200, session_json("new-access", "new-refresh"));
            }
            if request.url.ends_with("/v1/me") {
                if request.bearer.as_deref() == Some("old-access") {
                    self.barrier.wait().await;
                    return api_error(401, "auth.unauthorized", "caducado");
                }
                if request.bearer.as_deref() == Some("new-access") {
                    return respond(200, user_json());
                }
            }
            Err(AppError::network("network.unreachable", "inesperado"))
        }
    }

    let race = Arc::new(RaceTransport {
        requests: Mutex::new(Vec::new()),
        refresh_calls: AtomicUsize::new(0),
        barrier: Barrier::new(2),
    });
    let store = Arc::new(MemoryTokenStore::new());
    let client = ApiClient::new("https://api.promptvault.test", race.clone(), store.clone());
    // Sembrar tokens sin pasar por la red del transporte de carrera.
    let seed_transport = QueueTransport::new(vec![respond(
        200,
        session_json("old-access", "old-refresh"),
    )]);
    let seed_client = ApiClient::new(
        "https://api.promptvault.test",
        seed_transport,
        store.clone(),
    );
    seed_client
        .login("ana@example.com", "ClaveSegura123!")
        .await
        .expect("sembrar sesión");
    let svc = CommunityService::from_client(Arc::new(client));

    let (first, second) = tokio::join!(svc.me(), svc.me());
    assert_eq!(first.expect("primera").email, "ana@example.com");
    assert_eq!(second.expect("segunda").email, "ana@example.com");
    assert_eq!(race.refresh_calls.load(Ordering::SeqCst), 1);
    let requests = race.requests.lock().expect("lock").clone();
    assert_eq!(
        requests
            .iter()
            .filter(|request| request.bearer.as_deref() == Some("new-access"))
            .count(),
        2
    );
}

#[tokio::test]
async fn logout_revoca_mejor_esfuerzo_y_siempre_limpia_tokens() {
    let (svc, transport, store) = service(vec![]);
    seed_session(&store).await;
    transport
        .responses
        .lock()
        .expect("lock")
        .push_back(empty(204));

    svc.logout().await.expect("logout");
    assert!(store.peek().await.is_none());

    let requests = transport.requests();
    let logout = requests.last().expect("logout");
    assert_eq!(logout.url, "https://api.promptvault.test/v1/auth/logout");
    assert_eq!(logout.bearer.as_deref(), Some("old-access"));
    let body: Value = serde_json::from_str(logout.body.as_deref().expect("cuerpo")).expect("JSON");
    assert_eq!(body["refreshToken"], "old-refresh");

    // Fallo de red: igual limpia los tokens locales.
    seed_session(&store).await;
    transport
        .responses
        .lock()
        .expect("lock")
        .push_back(Err(AppError::network("network.unreachable", "sin red")));
    svc.logout().await.expect("logout offline");
    assert!(store.peek().await.is_none());
}

// ── Cuenta ──────────────────────────────────────────────────────────────────

#[tokio::test]
async fn perfil_sesiones_exportacion_y_baja_usan_los_endpoints_correctos() {
    let (svc, transport, store) = service(vec![]);
    seed_session(&store).await;
    let sessions = json!([{
        "id": "01ARZ3NDEKTSV4RRFFQ69G5FAA",
        "createdAt": "2026-01-01T00:00:00Z",
        "lastUsedAt": "2026-01-02T00:00:00Z",
        "current": true,
        "userAgent": "PromptVault/0.1.1"
    }]);
    let export = json!({
        "exportedAt": "2026-01-03T00:00:00Z",
        "account": { "email": "ana@example.com" },
        "prompts": []
    });
    transport.responses.lock().expect("lock").extend([
        respond(200, user_json()),
        respond(200, sessions),
        respond(200, export),
        empty(204),
    ]);

    let me = svc.me().await.expect("me");
    assert_eq!(me.id, "01ARZ3NDEKTSV4RRFFQ69G5FAV");
    let list = svc.sessions().await.expect("sesiones");
    assert_eq!(list.len(), 1);
    assert!(list[0].current);
    let exported = svc.export_account().await.expect("export");
    assert_eq!(exported.exported_at, "2026-01-03T00:00:00Z");
    let payload: Value = serde_json::from_str(&exported.payload_json).expect("JSON");
    assert_eq!(payload["account"]["email"], "ana@example.com");
    assert!(!exported.payload_json.contains("old-access"));
    svc.revoke_all_sessions().await.expect("revocar todas");
    assert!(store.peek().await.is_none());

    let requests = transport.requests();
    let tail: Vec<(HttpMethod, &str)> = requests
        .iter()
        .map(|request| (request.method, request.url.as_str()))
        .collect();
    assert_eq!(
        tail,
        vec![
            (HttpMethod::Get, "https://api.promptvault.test/v1/me"),
            (
                HttpMethod::Get,
                "https://api.promptvault.test/v1/me/sessions"
            ),
            (
                HttpMethod::Post,
                "https://api.promptvault.test/v1/me/export"
            ),
            (
                HttpMethod::Delete,
                "https://api.promptvault.test/v1/me/sessions"
            ),
        ]
    );
    assert!(requests[2].body.is_none(), "export es POST sin cuerpo");
    assert_eq!(requests[2].bearer.as_deref(), Some("old-access"));

    seed_session(&store).await;
    transport
        .responses
        .lock()
        .expect("lock")
        .push_back(empty(204));
    svc.delete_account().await.expect("eliminar cuenta");
    assert!(store.peek().await.is_none());
    let last = transport.requests().pop().expect("última");
    assert_eq!(last.method, HttpMethod::Delete);
    assert_eq!(last.url, "https://api.promptvault.test/v1/me");
}

// ── Catálogo y reportes ─────────────────────────────────────────────────────

#[tokio::test]
async fn listado_publico_codifica_filtros_y_valida_antes_de_llamar() {
    let (svc, transport, _store) = service(vec![respond(
        200,
        json!({
            "items": [{
                "id": "01ARZ3NDEKTSV4RRFFQ69G5FAB",
                "title": "Resumen",
                "excerpt": "texto",
                "authorName": "Ana",
                "tags": ["Rust"],
                "license": "MIT",
                "copyCount": 7,
                "publishedAt": "2026-01-04T00:00:00Z"
            }],
            "nextCursor": "r:10"
        }),
    )]);

    let page = svc
        .list_prompts(CommunityListQuery {
            q: Some("  hola mundo  ".to_string()),
            category: Some("Ingeniería".to_string()),
            tag: Some("rust".to_string()),
            sort: Some("popular".to_string()),
            limit: Some(IdString("10".to_string())),
            cursor: Some("r:5".to_string()),
        })
        .await
        .expect("listado");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].title, "Resumen");
    assert_eq!(page.items[0].copy_count.0, "7");
    assert_eq!(page.next_cursor.as_deref(), Some("r:10"));

    let requests = transport.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].method, HttpMethod::Get);
    assert_eq!(requests[0].bearer, None);
    assert_eq!(
        requests[0].url,
        "https://api.promptvault.test/v1/community/prompts?q=hola%20mundo&category=Ingenier%C3%ADa&tag=rust&sort=popular&limit=10&cursor=r%3A5"
    );

    let bad_sort = svc
        .list_prompts(CommunityListQuery {
            sort: Some("aleatorio".to_string()),
            ..CommunityListQuery::default()
        })
        .await
        .expect_err("sort inválido");
    assert_eq!(bad_sort.code, "validation.invalid");
    assert_eq!(bad_sort.field.as_deref(), Some("sort"));

    let bad_limit = svc
        .list_prompts(CommunityListQuery {
            limit: Some(IdString("51".to_string())),
            ..CommunityListQuery::default()
        })
        .await
        .expect_err("limit inválido");
    assert_eq!(bad_limit.field.as_deref(), Some("limit"));
    assert_eq!(transport.requests().len(), 1);
}

#[tokio::test]
async fn detalle_publicacion_edicion_copia_y_reporte_mapean_contrato() {
    let prompt_json = json!({
        "id": "01ARZ3NDEKTSV4RRFFQ69G5FAC",
        "title": "Título",
        "excerpt": "Extracto",
        "authorName": "Ana",
        "tags": ["Rust"],
        "license": "CC-BY-4.0",
        "copyCount": 3,
        "publishedAt": "2026-01-04T00:00:00Z",
        "body": "Cuerpo completo",
        "category": "Ingeniería",
        "status": "published",
        "currentVersionNumber": 2
    });
    let (svc, transport, store) = service(vec![]);
    seed_session(&store).await;
    transport.responses.lock().expect("lock").extend([
        respond(200, prompt_json.clone()),
        respond(201, prompt_json.clone()),
        respond(200, prompt_json.clone()),
        empty(204),
        respond(
            201,
            json!({ "id": "01ARZ3NDEKTSV4RRFFQ69G5FAD", "status": "open" }),
        ),
    ]);

    let detail = svc
        .get_prompt("01ARZ3NDEKTSV4RRFFQ69G5FAC")
        .await
        .expect("detalle");
    assert_eq!(detail.body, "Cuerpo completo");
    assert_eq!(detail.current_version_number.0, "2");

    let published = svc
        .publish_prompt(PublishCommunityPromptInput {
            local_sync_id: "01ARZ3NDEKTSV4RRFFQ69G5FAE".to_string(),
            version_number: IdString("2".to_string()),
            title: "  Título  ".to_string(),
            body: "Cuerpo".to_string(),
            tags: vec!["Rust".to_string(), " rust ".to_string()],
            category: Some(" Ingeniería ".to_string()),
            license: "MIT".to_string(),
        })
        .await
        .expect("publicar");
    assert_eq!(published.id, prompt_json["id"]);

    let updated = svc
        .update_prompt(UpdateCommunityPromptInput {
            id: "01ARZ3NDEKTSV4RRFFQ69G5FAC".to_string(),
            title: Some("Nuevo título".to_string()),
            tags: None,
            license: Some("MIT".to_string()),
        })
        .await
        .expect("editar");
    assert_eq!(updated.title, "Título");

    svc.copy_prompt(CopyCommunityPromptInput {
        id: "01ARZ3NDEKTSV4RRFFQ69G5FAC".to_string(),
        client_event_id: "evento-1".to_string(),
    })
    .await
    .expect("copiar");

    let report = svc
        .report_prompt(ReportCommunityPromptInput {
            community_prompt_id: "01ARZ3NDEKTSV4RRFFQ69G5FAC".to_string(),
            reason: "spam".to_string(),
            detail: Some("detalle".to_string()),
        })
        .await
        .expect("reportar");
    assert_eq!(report.id, "01ARZ3NDEKTSV4RRFFQ69G5FAD");
    assert_eq!(report.status, "open");

    let empty_patch = svc
        .update_prompt(UpdateCommunityPromptInput {
            id: "01ARZ3NDEKTSV4RRFFQ69G5FAC".to_string(),
            title: None,
            tags: None,
            license: None,
        })
        .await
        .expect_err("patch vacío");
    assert_eq!(empty_patch.code, "validation.invalid");
    assert_eq!(empty_patch.field.as_deref(), Some("body"));

    let bad_reason = svc
        .report_prompt(ReportCommunityPromptInput {
            community_prompt_id: "01ARZ3NDEKTSV4RRFFQ69G5FAC".to_string(),
            reason: "inventado".to_string(),
            detail: None,
        })
        .await
        .expect_err("reason inválido");
    assert_eq!(bad_reason.code, "validation.invalid");

    let requests = transport.requests();
    let tail: Vec<(HttpMethod, &str)> = requests
        .iter()
        .map(|request| (request.method, request.url.as_str()))
        .collect();
    assert_eq!(
        tail,
        vec![
            (
                HttpMethod::Get,
                "https://api.promptvault.test/v1/community/prompts/01ARZ3NDEKTSV4RRFFQ69G5FAC"
            ),
            (
                HttpMethod::Post,
                "https://api.promptvault.test/v1/community/prompts"
            ),
            (
                HttpMethod::Patch,
                "https://api.promptvault.test/v1/community/prompts/01ARZ3NDEKTSV4RRFFQ69G5FAC"
            ),
            (
                HttpMethod::Post,
                "https://api.promptvault.test/v1/community/prompts/01ARZ3NDEKTSV4RRFFQ69G5FAC/copy"
            ),
            (HttpMethod::Post, "https://api.promptvault.test/v1/reports"),
        ]
    );
    let publish: Value =
        serde_json::from_str(requests[1].body.as_deref().expect("cuerpo")).expect("JSON");
    assert_eq!(publish["localSyncId"], "01ARZ3NDEKTSV4RRFFQ69G5FAE");
    assert_eq!(publish["versionNumber"], 2);
    assert_eq!(publish["title"], "Título");
    assert_eq!(publish["tags"], json!(["Rust", "rust"]));
    assert_eq!(publish["category"], "Ingeniería");
    assert_eq!(publish["license"], "MIT");
    let patch: Value =
        serde_json::from_str(requests[2].body.as_deref().expect("cuerpo")).expect("JSON");
    assert_eq!(patch["title"], "Nuevo título");
    assert!(patch.get("tags").is_none());
    let copy: Value =
        serde_json::from_str(requests[3].body.as_deref().expect("cuerpo")).expect("JSON");
    assert_eq!(copy["clientEventId"], "evento-1");
    let report: Value =
        serde_json::from_str(requests[4].body.as_deref().expect("cuerpo")).expect("JSON");
    assert_eq!(report["communityPromptId"], "01ARZ3NDEKTSV4RRFFQ69G5FAC");
    assert_eq!(report["reason"], "spam");
    assert_eq!(report["detail"], "detalle");
}

#[tokio::test]
async fn conflictos_de_catalogo_y_autorizacion_conservan_codigo_estable() {
    let (svc, transport, store) = service(vec![]);
    seed_session(&store).await;
    transport.responses.lock().expect("lock").extend([
        api_error(409, "community.already_published", "ya publicado"),
        api_error(429, "community.publish_quota", "cuota"),
        api_error(403, "community.forbidden", "ajeno"),
        api_error(404, "reports.target_not_found", "no existe"),
    ]);

    let publish_input = || PublishCommunityPromptInput {
        local_sync_id: "01ARZ3NDEKTSV4RRFFQ69G5FAE".to_string(),
        version_number: IdString("1".to_string()),
        title: "Título".to_string(),
        body: "Cuerpo".to_string(),
        tags: vec![],
        category: None,
        license: "CC0-1.0".to_string(),
    };
    let conflict = svc
        .publish_prompt(publish_input())
        .await
        .expect_err("duplicado");
    assert_eq!(conflict.kind, ErrorKind::Conflict);
    assert_eq!(conflict.code, "community.already_published");

    let quota = svc
        .publish_prompt(publish_input())
        .await
        .expect_err("cuota");
    assert_eq!(quota.kind, ErrorKind::RateLimited);
    assert_eq!(quota.code, "community.publish_quota");

    let forbidden = svc
        .update_prompt(UpdateCommunityPromptInput {
            id: "01ARZ3NDEKTSV4RRFFQ69G5FAC".to_string(),
            title: Some("Título".to_string()),
            tags: None,
            license: None,
        })
        .await
        .expect_err("ajeno");
    assert_eq!(forbidden.kind, ErrorKind::Unauthorized);
    assert_eq!(forbidden.code, "community.forbidden");

    let missing = svc
        .report_prompt(ReportCommunityPromptInput {
            community_prompt_id: "01ARZ3NDEKTSV4RRFFQ69G5FAC".to_string(),
            reason: "spam".to_string(),
            detail: None,
        })
        .await
        .expect_err("target no encontrado");
    assert_eq!(missing.kind, ErrorKind::NotFound);
    assert_eq!(missing.code, "reports.target_not_found");
}

#[tokio::test]
async fn error_de_red_por_respuesta_invalida_mantiene_codigo_de_red() {
    let transport = QueueTransport::new(vec![Ok(HttpResponse {
        status: 200,
        retry_after: None,
        body: b"no-json".to_vec(),
    })]);
    let store = Arc::new(MemoryTokenStore::new());
    let svc = CommunityService::with_transport(
        "https://api.promptvault.test".to_string(),
        transport,
        store,
    );
    let error = svc
        .get_prompt("01ARZ3NDEKTSV4RRFFQ69G5FAC")
        .await
        .expect_err("respuesta inválida");
    assert_eq!(error.kind, ErrorKind::Network);
    assert_eq!(error.code, "network.invalid_response");
}

#[tokio::test]
async fn ids_invalidos_devuelven_not_found_sin_llamar_al_api() {
    let (svc, transport, _store) = service(vec![]);
    let invalid_id = "no-es-ulid";

    let detail = svc
        .get_prompt(invalid_id)
        .await
        .expect_err("detalle inválido");
    assert_eq!(detail.kind, ErrorKind::NotFound);
    assert_eq!(detail.code, "community.not_found");

    let update = svc
        .update_prompt(UpdateCommunityPromptInput {
            id: invalid_id.to_string(),
            title: Some("Título".to_string()),
            tags: None,
            license: None,
        })
        .await
        .expect_err("edición inválida");
    assert_eq!(update.code, "community.not_found");

    // Un parche vacío falla por validación antes que por id, como el servidor.
    let empty_patch = svc
        .update_prompt(UpdateCommunityPromptInput {
            id: invalid_id.to_string(),
            title: None,
            tags: None,
            license: None,
        })
        .await
        .expect_err("parche vacío");
    assert_eq!(empty_patch.code, "validation.invalid");
    assert_eq!(empty_patch.field.as_deref(), Some("body"));

    let delete = svc
        .delete_prompt(invalid_id)
        .await
        .expect_err("retiro inválido");
    assert_eq!(delete.code, "community.not_found");

    // `clientEventId` se valida antes que el objetivo, igual que en el servidor.
    let bad_event = svc
        .copy_prompt(CopyCommunityPromptInput {
            id: invalid_id.to_string(),
            client_event_id: "   ".to_string(),
        })
        .await
        .expect_err("evento vacío");
    assert_eq!(bad_event.code, "validation.invalid");
    assert_eq!(bad_event.field.as_deref(), Some("clientEventId"));

    let copy = svc
        .copy_prompt(CopyCommunityPromptInput {
            id: invalid_id.to_string(),
            client_event_id: "evento-1".to_string(),
        })
        .await
        .expect_err("copia inválida");
    assert_eq!(copy.code, "community.not_found");

    // Reporte: el objetivo inválido se rechaza antes del motivo y como 404.
    let report = svc
        .report_prompt(ReportCommunityPromptInput {
            community_prompt_id: invalid_id.to_string(),
            reason: "inventado".to_string(),
            detail: None,
        })
        .await
        .expect_err("reporte inválido");
    assert_eq!(report.kind, ErrorKind::NotFound);
    assert_eq!(report.code, "reports.target_not_found");

    assert!(
        transport.requests().is_empty(),
        "ningún id inválido llega al API"
    );
}
