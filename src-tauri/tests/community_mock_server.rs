//! Pruebas de integración del transporte HTTP real (`reqwest`) contra un
//! servidor local mínimo: sin red externa ni servicios del sistema.

#![cfg(feature = "community")]

use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use promptvault_lib::community::dto::LoginInput;
use promptvault_lib::community::http::ReqwestTransport;
use promptvault_lib::community::service::CommunityService;
use promptvault_lib::community::tokens::MemoryTokenStore;
use promptvault_lib::errors::ErrorKind;

#[derive(Debug, Clone)]
struct MockRequest {
    method: String,
    target: String,
    headers: HashMap<String, String>,
    body: String,
}

impl MockRequest {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }
}

struct MockResponse {
    status: u16,
    reason: &'static str,
    headers: Vec<(&'static str, String)>,
    body: String,
    declared_content_length: Option<usize>,
}

impl MockResponse {
    fn json(status: u16, reason: &'static str, body: serde_json::Value) -> Self {
        Self::with_body(
            status,
            reason,
            vec![("Content-Type", "application/json".to_string())],
            serde_json::to_string(&body).expect("serializar cuerpo"),
        )
    }

    fn error(status: u16, reason: &'static str, code: &str, message: &str) -> Self {
        Self::json(
            status,
            reason,
            serde_json::json!({ "error": { "code": code, "message": message } }),
        )
    }

    fn with_header(mut self, name: &'static str, value: &str) -> Self {
        self.headers.push((name, value.to_string()));
        self
    }

    fn with_declared_length(mut self, length: usize) -> Self {
        self.declared_content_length = Some(length);
        self
    }

    fn with_body(
        status: u16,
        reason: &'static str,
        headers: Vec<(&'static str, String)>,
        body: String,
    ) -> Self {
        Self {
            status,
            reason,
            headers,
            body,
            declared_content_length: None,
        }
    }
}

struct MockServer {
    base_url: String,
    requests: Arc<Mutex<Vec<MockRequest>>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockServer {
    fn start(responses: Vec<MockResponse>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("enlazar servidor local");
        let address = listener.local_addr().expect("dirección local");
        listener
            .set_nonblocking(true)
            .expect("listener no bloqueante");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&requests);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let mut pending: VecDeque<MockResponse> = responses.into();

        let handle = thread::spawn(move || {
            while !stop_flag.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        stream.set_nonblocking(false).expect("conexión bloqueante");
                        stream
                            .set_read_timeout(Some(Duration::from_secs(5)))
                            .expect("timeout de lectura");
                        let request = read_request(&mut stream);
                        recorded.lock().expect("lock").push(request);
                        if let Some(response) = pending.pop_front() {
                            write_response(&mut stream, &response);
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => panic!("error de accept: {error}"),
                }
            }
        });

        Self {
            base_url: format!("http://{address}"),
            requests,
            stop,
            handle: Some(handle),
        }
    }

    fn requests(&self) -> Vec<MockRequest> {
        self.requests.lock().expect("lock").clone()
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn find_header_end(bytes: &[u8]) -> Option<usize> {
    bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|position| position + 4)
}

fn read_request(stream: &mut TcpStream) -> MockRequest {
    let mut raw = Vec::new();
    let mut buffer = [0u8; 2048];
    let header_end = loop {
        let read = stream.read(&mut buffer).expect("leer solicitud");
        assert!(read > 0, "conexión cerrada antes de completar cabeceras");
        raw.extend_from_slice(&buffer[..read]);
        if let Some(position) = find_header_end(&raw) {
            break position;
        }
        assert!(raw.len() <= 64 * 1024, "cabeceras demasiado grandes");
    };

    let header_text = String::from_utf8_lossy(&raw[..header_end]).to_string();
    let mut lines = header_text.split("\r\n");
    let request_line = lines.next().expect("línea de solicitud");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().expect("método").to_string();
    let target = parts.next().expect("target").to_string();

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }

    let content_length = headers
        .get("content-length")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = raw[header_end..].to_vec();
    while body.len() < content_length {
        let read = stream.read(&mut buffer).expect("leer cuerpo");
        if read == 0 {
            break;
        }
        body.extend_from_slice(&buffer[..read]);
    }
    body.truncate(content_length);

    MockRequest {
        method,
        target,
        headers,
        body: String::from_utf8_lossy(&body).to_string(),
    }
}

fn write_response(stream: &mut TcpStream, response: &MockResponse) {
    let mut raw = format!("HTTP/1.1 {} {}\r\n", response.status, response.reason);
    raw.push_str("Connection: close\r\n");
    for (name, value) in &response.headers {
        raw.push_str(&format!("{name}: {value}\r\n"));
    }
    let content_length = response
        .declared_content_length
        .unwrap_or(response.body.len());
    raw.push_str(&format!("Content-Length: {content_length}\r\n\r\n"));
    raw.push_str(&response.body);
    stream
        .write_all(raw.as_bytes())
        .expect("escribir respuesta");
    stream.flush().expect("vaciar respuesta");
}

fn user_json() -> serde_json::Value {
    serde_json::json!({
        "id": "01ARZ3NDEKTSV4RRFFQ69G5FAV",
        "email": "ana@example.com",
        "emailVerified": true,
        "createdAt": "2026-01-01T00:00:00Z"
    })
}

fn session_json(access: &str, refresh: &str) -> serde_json::Value {
    serde_json::json!({
        "accessToken": access,
        "refreshToken": refresh,
        "expiresIn": 900,
        "user": user_json()
    })
}

fn login_input() -> LoginInput {
    LoginInput {
        email: "Ana@Example.com".to_string(),
        password: "ClaveSegura123!".to_string(),
    }
}

#[tokio::test]
async fn reqwest_real_rota_sesion_contra_servidor_local() {
    let server = MockServer::start(vec![
        MockResponse::json(200, "OK", session_json("access-old", "refresh-old")),
        MockResponse::error(401, "Unauthorized", "auth.unauthorized", "caducado"),
        MockResponse::json(200, "OK", session_json("access-new", "refresh-new")),
        MockResponse::json(200, "OK", user_json()),
    ]);
    let store = Arc::new(MemoryTokenStore::new());
    let transport = Arc::new(ReqwestTransport::new().expect("transporte real"));
    let service =
        CommunityService::with_transport(server.base_url.clone(), transport, store.clone());

    let user = service.login(login_input()).await.expect("login real");
    assert_eq!(user.email, "ana@example.com");
    let me = service.me().await.expect("me tras refresco real");
    assert_eq!(me.id, "01ARZ3NDEKTSV4RRFFQ69G5FAV");
    let session = store.peek().await.expect("sesión guardada");
    assert!(format!("{session:?}").contains("redacted"));

    let requests = server.requests();
    assert_eq!(requests.len(), 4);
    assert_eq!(requests[0].method, "POST");
    assert_eq!(requests[0].target, "/v1/auth/login");
    assert_eq!(requests[0].header("authorization"), None);
    let content_type = requests[0].header("content-type").expect("content-type");
    assert!(content_type.starts_with("application/json"));
    let user_agent = requests[0].header("user-agent").expect("user-agent");
    assert!(user_agent.starts_with("PromptVault/"));
    let login_body: serde_json::Value =
        serde_json::from_str(&requests[0].body).expect("JSON de login");
    assert_eq!(login_body["email"], "ana@example.com");
    assert_eq!(login_body["password"], "ClaveSegura123!");

    assert_eq!(requests[1].method, "GET");
    assert_eq!(requests[1].target, "/v1/me");
    assert_eq!(
        requests[1].header("authorization"),
        Some("Bearer access-old")
    );

    assert_eq!(requests[2].method, "POST");
    assert_eq!(requests[2].target, "/v1/auth/refresh");
    assert_eq!(requests[2].header("authorization"), None);
    let refresh_body: serde_json::Value =
        serde_json::from_str(&requests[2].body).expect("JSON de refresh");
    assert_eq!(refresh_body["refreshToken"], "refresh-old");

    assert_eq!(requests[3].method, "GET");
    assert_eq!(requests[3].target, "/v1/me");
    assert_eq!(
        requests[3].header("authorization"),
        Some("Bearer access-new")
    );
}

#[tokio::test]
async fn reqwest_real_mapea_429_y_retry_after_del_servidor_local() {
    let server = MockServer::start(vec![MockResponse::error(
        429,
        "Too Many Requests",
        "rate_limited",
        "demasiadas solicitudes",
    )
    .with_header("Retry-After", "17")]);
    let store = Arc::new(MemoryTokenStore::new());
    let transport = Arc::new(ReqwestTransport::new().expect("transporte real"));
    let service =
        CommunityService::with_transport(server.base_url.clone(), transport, store.clone());

    let error = service.login(login_input()).await.expect_err("429 real");
    assert_eq!(error.kind, ErrorKind::RateLimited);
    assert_eq!(error.code, "rate_limited");
    assert!(error.message.contains("17"));
    assert!(store.peek().await.is_none());
    assert_eq!(server.requests().len(), 1);
}

#[tokio::test]
async fn reqwest_real_rechaza_respuesta_que_supera_el_tope() {
    let server = MockServer::start(vec![MockResponse::with_body(
        200,
        "OK",
        vec![("Content-Type", "application/json".to_string())],
        "{}".to_string(),
    )
    .with_declared_length(16 * 1024 * 1024 + 1)]);
    let store = Arc::new(MemoryTokenStore::new());
    let transport = Arc::new(ReqwestTransport::new().expect("transporte real"));
    let service = CommunityService::with_transport(server.base_url.clone(), transport, store);

    let error = service
        .login(login_input())
        .await
        .expect_err("respuesta demasiado grande");
    assert_eq!(error.kind, ErrorKind::Network);
    assert_eq!(error.code, "network.invalid_response");
    assert_eq!(server.requests().len(), 1);
}
