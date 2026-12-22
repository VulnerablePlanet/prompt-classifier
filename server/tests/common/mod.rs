#![allow(dead_code)]

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use promptvault_server::email::{EmailError, EmailSender};
use promptvault_server::{build_router, AppState, Config};
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;

#[derive(Debug, Clone)]
pub struct SentEmail {
    pub kind: &'static str,
    pub to: String,
    pub token: String,
}

#[derive(Default)]
pub struct CaptureEmail {
    sent: Mutex<Vec<SentEmail>>,
}

impl CaptureEmail {
    pub fn count_for(&self, kind: &str, to: &str) -> usize {
        self.sent
            .lock()
            .expect("lock outbox")
            .iter()
            .filter(|mail| mail.kind == kind && mail.to == to)
            .count()
    }

    pub fn last_token(&self, kind: &str, to: &str) -> Option<String> {
        self.sent
            .lock()
            .expect("lock outbox")
            .iter()
            .rev()
            .find(|mail| mail.kind == kind && mail.to == to)
            .map(|mail| mail.token.clone())
    }
}

#[async_trait]
impl EmailSender for CaptureEmail {
    async fn send_verification(&self, to: &str, token: &str) -> Result<(), EmailError> {
        self.sent.lock().expect("lock outbox").push(SentEmail {
            kind: "verification",
            to: to.to_string(),
            token: token.to_string(),
        });
        Ok(())
    }

    async fn send_password_reset(&self, to: &str, token: &str) -> Result<(), EmailError> {
        self.sent.lock().expect("lock outbox").push(SentEmail {
            kind: "password-reset",
            to: to.to_string(),
            token: token.to_string(),
        });
        Ok(())
    }
}

pub struct TestResponse {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub raw: String,
    pub json: Value,
}

pub struct TestApp {
    pub router: Router,
    pub email: Arc<CaptureEmail>,
    pub pool: PgPool,
    pub state: AppState,
}

impl TestApp {
    pub async fn new(pool: PgPool) -> Self {
        Self::with_config(pool, Config::default()).await
    }

    pub async fn with_config(pool: PgPool, config: Config) -> Self {
        let _ = tracing_subscriber::fmt()
            .with_env_filter("promptvault_server=error")
            .with_test_writer()
            .try_init();
        let email = Arc::new(CaptureEmail::default());
        let state = AppState::new(pool.clone(), config, email.clone())
            .await
            .expect("estado de test");
        let router = build_router(state.clone());
        Self {
            router,
            email,
            pool,
            state,
        }
    }

    pub async fn request(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> TestResponse {
        let mut builder = Request::builder().method(method).uri(path);
        if token.is_some() || body.is_some() {
            builder = builder.header("content-type", "application/json");
        }
        if let Some(token) = token {
            builder = builder.header("authorization", format!("Bearer {token}"));
        }
        let request = match body {
            Some(value) => builder
                .body(Body::from(
                    serde_json::to_vec(&value).expect("serializar body"),
                ))
                .expect("request"),
            None => builder.body(Body::empty()).expect("request"),
        };
        self.send(request).await
    }

    pub async fn send(&self, request: Request<Body>) -> TestResponse {
        let response = self
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("respuesta HTTP");
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("leer body")
            .to_bytes();
        let raw = String::from_utf8_lossy(&bytes).into_owned();
        let json = serde_json::from_str(&raw).unwrap_or(Value::Null);
        TestResponse {
            status,
            headers,
            raw,
            json,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Session {
    pub access: String,
    pub refresh: String,
    pub user_id: String,
    pub email: String,
}

pub const STRONG_PASSWORD: &str = "Clave-Segura-2026!";

pub async fn register(app: &TestApp, email: &str, password: &str) -> TestResponse {
    app.request(
        "POST",
        "/v1/auth/register",
        None,
        Some(json!({ "email": email, "password": password })),
    )
    .await
}

pub async fn verify_registered(app: &TestApp, email: &str) {
    let normalized = email.to_ascii_lowercase();
    let token = app
        .email
        .last_token("verification", &normalized)
        .expect("token de verificación capturado");
    let response = app
        .request(
            "POST",
            "/v1/auth/verify-email",
            None,
            Some(json!({ "token": token })),
        )
        .await;
    assert_eq!(
        response.status,
        StatusCode::NO_CONTENT,
        "verify-email falló: {}",
        response.raw
    );
}

pub async fn login(app: &TestApp, email: &str, password: &str) -> TestResponse {
    app.request(
        "POST",
        "/v1/auth/login",
        None,
        Some(json!({ "email": email, "password": password })),
    )
    .await
}

pub async fn register_verify_login(app: &TestApp, email: &str, password: &str) -> Session {
    let response = register(app, email, password).await;
    assert_eq!(
        response.status,
        StatusCode::ACCEPTED,
        "register falló: {}",
        response.raw
    );
    verify_registered(app, email).await;
    let response = login(app, email, password).await;
    assert_eq!(
        response.status,
        StatusCode::OK,
        "login falló: {}",
        response.raw
    );
    Session {
        access: response.json["accessToken"]
            .as_str()
            .expect("accessToken")
            .to_string(),
        refresh: response.json["refreshToken"]
            .as_str()
            .expect("refreshToken")
            .to_string(),
        user_id: response.json["user"]["id"]
            .as_str()
            .expect("user.id")
            .to_string(),
        email: email.to_ascii_lowercase(),
    }
}

pub fn now_iso() -> String {
    promptvault_server::time_utils::format_ts(promptvault_server::time_utils::now_utc())
}

pub fn later_iso(millis: i64) -> String {
    let now = promptvault_server::time_utils::now_utc();
    promptvault_server::time_utils::format_ts(now + time::Duration::milliseconds(millis))
}
