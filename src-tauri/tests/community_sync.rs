//! Pruebas de integración del motor de sincronización Comunidad (D-42).
//!
//! Cubren push por lotes con conflictos, pull paginado aplicado en SQLite,
//! exclusión de conflictos locales, colisiones de clave natural, payloads
//! inválidos y registro de errores sin red real.

#![cfg(feature = "community")]

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use promptvault_lib::community::http::{
    ApiClient, HttpMethod, HttpRequest, HttpResponse, HttpTransport,
};
use promptvault_lib::community::sync::CommunitySync;
use promptvault_lib::community::tokens::MemoryTokenStore;
use promptvault_lib::dto::{CaptureSource, CreatePromptInput};
use promptvault_lib::errors::{AppError, ErrorKind};
use promptvault_lib::infrastructure::clock::SystemClock;
use promptvault_lib::infrastructure::db::Database;
use promptvault_lib::infrastructure::migrator;
use promptvault_lib::repositories::sqlite::SqliteOutboxRepo;
use promptvault_lib::repositories::{OutboxRepo, SyncApplyRepo};
use promptvault_lib::services::{PromptWriter, SearchService};
use serde_json::{json, Value};
use sqlx::Row;

const BASE_URL: &str = "https://api.promptvault.test";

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

fn session_response() -> HttpResponse {
    HttpResponse {
        status: 200,
        retry_after: None,
        body: serde_json::to_vec(&json!({
            "accessToken": "access-sync",
            "refreshToken": "refresh-sync",
            "expiresIn": 900,
            "user": {
                "id": "01ARZ3NDEKTSV4RRFFQ69G5FAV",
                "email": "ana@example.com",
                "emailVerified": true,
                "createdAt": "2026-01-01T00:00:00Z"
            }
        }))
        .expect("JSON"),
    }
}

struct Harness {
    db: Database,
    writer: PromptWriter,
    search: SearchService,
    sync: CommunitySync,
    transport: Arc<QueueTransport>,
    store: Arc<MemoryTokenStore>,
    _dir: tempfile::TempDir,
}

async fn setup_with_session(
    responses: Vec<Result<HttpResponse, AppError>>,
    seed_session: bool,
) -> Harness {
    let dir = tempfile::TempDir::new().expect("directorio temporal");
    let db_path = dir.path().join("community_sync.db");
    let db = Database::open(&db_path).await.expect("abrir base");
    migrator::ensure_schema(db.pool(), &db_path, &SystemClock)
        .await
        .expect("migrar base");
    let clock = Arc::new(SystemClock);
    let transport = QueueTransport::new(responses);
    let store = Arc::new(MemoryTokenStore::new());
    if seed_session {
        let seed_transport = QueueTransport::new(vec![Ok(session_response())]);
        let seed_client = ApiClient::new(BASE_URL, seed_transport, store.clone());
        seed_client
            .login("ana@example.com", "ClaveSegura123!")
            .await
            .expect("sembrar sesión");
    }
    let client = Arc::new(ApiClient::new(BASE_URL, transport.clone(), store.clone()));
    let sync = CommunitySync::new(db.clone(), client);
    Harness {
        writer: PromptWriter::new(db.clone(), clock),
        search: SearchService::new(db.clone()),
        db,
        sync,
        transport,
        store,
        _dir: dir,
    }
}

fn prompt_input(title: &str, body: &str, tags: &[&str]) -> CreatePromptInput {
    CreatePromptInput {
        title: Some(title.to_string()),
        body: body.to_string(),
        tags: tags.iter().map(|tag| (*tag).to_string()).collect(),
        category_id: None,
        source: CaptureSource::Editor,
    }
}

async fn outbox_row(h: &Harness, op_id: &str) -> (String, Option<String>, i64) {
    let row = sqlx::query("SELECT state, last_error, attempt_count FROM outbox WHERE op_id = ?1")
        .bind(op_id)
        .fetch_one(h.db.pool())
        .await
        .expect("fila outbox");
    (
        row.get("state"),
        row.get("last_error"),
        row.get("attempt_count"),
    )
}

fn change(entity_type: &str, sync_id: &str, server_rev: i64, payload: Value) -> Value {
    json!({
        "entityType": entity_type,
        "syncId": sync_id,
        "serverRev": server_rev,
        "deletedAt": null,
        "payload": payload
    })
}

#[tokio::test]
async fn push_acepta_uno_marca_conflicto_y_no_reintenta_el_conflicto() {
    let h = setup_with_session(Vec::new(), true).await;
    h.writer
        .create(prompt_input("Local", "Cuerpo local", &[]))
        .await
        .expect("crear prompt");

    let ops = SqliteOutboxRepo
        .list_pending(h.db.pool(), 100)
        .await
        .expect("outbox");
    assert_eq!(ops.len(), 2, "prompt + versión inicial");
    // El orden de `op_id` dentro del mismo milisegundo es aleatorio: se
    // elige por tipo de entidad para que la prueba no dependa de ULIDs.
    let accepted = ops
        .iter()
        .find(|op| op.entity_type == "prompt")
        .expect("operación de prompt");
    let conflicted = ops
        .iter()
        .find(|op| op.entity_type == "prompt_version")
        .expect("operación de versión");

    h.transport.responses.lock().expect("lock").extend([
        respond(
            200,
            json!({
                "accepted": [{ "opId": accepted.op_id, "serverRev": 10 }],
                "conflicts": [{
                    "syncId": conflicted.entity_sync_id,
                    "reason": "body_diverged",
                    "localRev": 3,
                    "remoteRev": 7
                }],
                "cursor": "ignored-by-pull"
            }),
        ),
        respond(
            200,
            json!({ "changes": [], "cursor": "cjoxMQ", "hasMore": false }),
        ),
        respond(
            200,
            json!({ "changes": [], "cursor": "cjoxMQ", "hasMore": false }),
        ),
    ]);

    let result = h.sync.sync_now().await.expect("sync");
    assert_eq!(result.accepted.0, "1");
    assert_eq!(result.applied.0, "0");
    assert_eq!(result.skipped.0, "0");
    assert_eq!(result.conflicts.len(), 1);
    let conflict = &result.conflicts[0];
    assert_eq!(conflict.sync_id, conflicted.entity_sync_id);
    assert_eq!(conflict.entity_type, conflicted.entity_type);
    assert_eq!(conflict.reason, "body_diverged");
    assert_eq!(conflict.op_id.as_deref(), Some(conflicted.op_id.as_str()));
    assert_eq!(conflict.local_rev.0, conflicted.rev.to_string());
    assert_eq!(conflict.remote_rev.0, "7");

    assert_eq!(
        outbox_row(&h, &accepted.op_id).await,
        ("synced".to_string(), None, 0)
    );
    assert_eq!(
        outbox_row(&h, &conflicted.op_id).await,
        (
            "failed".to_string(),
            Some("conflict:body_diverged".to_string()),
            1
        )
    );

    // El conflicto no vuelve a enviarse; el pull usa el cursor guardado.
    h.sync.sync_now().await.expect("segundo sync");
    let requests = h.transport.requests();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[0].method, HttpMethod::Post);
    assert_eq!(requests[0].url, "https://api.promptvault.test/v1/sync/push");
    assert_eq!(requests[1].method, HttpMethod::Get);
    assert_eq!(
        requests[1].url,
        "https://api.promptvault.test/v1/sync/pull?limit=100"
    );
    assert_eq!(requests[2].method, HttpMethod::Get);
    assert_eq!(
        requests[2].url,
        "https://api.promptvault.test/v1/sync/pull?cursor=cjoxMQ&limit=100"
    );
    assert_eq!(requests[2].bearer.as_deref(), Some("access-sync"));

    let push_body: Value =
        serde_json::from_str(requests[0].body.as_deref().expect("cuerpo push")).expect("JSON");
    let device_id: String =
        sqlx::query_scalar("SELECT device_id FROM sync_state WHERE singleton = 1")
            .fetch_one(h.db.pool())
            .await
            .expect("device id");
    assert_eq!(push_body["deviceId"], device_id);
    let operations = push_body["operations"].as_array().expect("ops");
    assert_eq!(operations.len(), 2);
    let first = operations
        .iter()
        .find(|operation| operation["opId"] == accepted.op_id)
        .expect("operación aceptada en el lote");
    assert_eq!(first["entityType"], "prompt");
    assert_eq!(first["syncId"], accepted.entity_sync_id);
    assert_eq!(first["rev"], accepted.rev);
    assert!(first["payload"].is_object());
    assert_eq!(first["payload"]["title"], "Local");
    assert_eq!(first["payload"]["body"], "Cuerpo local");
    let second = operations
        .iter()
        .find(|operation| operation["opId"] == conflicted.op_id)
        .expect("operación en conflicto en el lote");
    assert_eq!(second["entityType"], "prompt_version");
    assert_eq!(second["syncId"], conflicted.entity_sync_id);

    let status = h.sync.status().await.expect("status");
    assert_eq!(status.cursor.as_deref(), Some("cjoxMQ"));
    assert_eq!(status.pending_ops.0, "1");
    assert_eq!(status.conflicts.0, "1");
    assert_eq!(status.last_error, None);
    assert!(status.last_sync_at.is_some());
    assert!(h.store.peek().await.is_some());
}

#[tokio::test]
async fn pull_aplica_padres_diferidos_version_inicial_y_derivados() {
    const CAT_PARENT: &str = "01ARZ3NDEKTSV4RRFFQ69G5CA1";
    const CAT_CHILD: &str = "01ARZ3NDEKTSV4RRFFQ69G5CA2";
    const TAG_RUST: &str = "01ARZ3NDEKTSV4RRFFQ69G5TA1";
    const PROMPT_ID: &str = "01ARZ3NDEKTSV4RRFFQ69G5PA1";
    const VERSION_ID: &str = "01ARZ3NDEKTSV4RRFFQ69G5VE1";
    const LINK_ID: &str = "01ARZ3NDEKTSV4RRFFQ69G5PK1";
    const CREATED: &str = "2026-01-05T10:00:00Z";
    const UPDATED: &str = "2026-01-05T10:01:00Z";

    let body = "Cuerpo remoto que debe indexarse y mostrarse completo en el detalle.";
    let h = setup_with_session(
        vec![respond(
            200,
            json!({
                "changes": [
                    change("category", CAT_CHILD, 2, json!({
                        "name": "Hijos",
                        "slug": "hijos",
                        "parentSyncId": CAT_PARENT,
                        "path": "/ignorada/",
                        "sortOrder": 2,
                        "createdAt": CREATED,
                        "updatedAt": UPDATED
                    })),
                    change("prompt_version", VERSION_ID, 5, json!({
                        "promptSyncId": PROMPT_ID,
                        "versionNumber": 1,
                        "title": "Prompt remoto",
                        "body": body,
                        "bodySize": body.len(),
                        "tokenEstimate": 12,
                        "changeKind": "initial",
                        "editorNote": null,
                        "createdAt": CREATED
                    })),
                    change("category", CAT_PARENT, 1, json!({
                        "name": "Padre",
                        "slug": "padre",
                        "parentSyncId": null,
                        "sortOrder": 1,
                        "createdAt": CREATED,
                        "updatedAt": UPDATED
                    })),
                    change("tag", TAG_RUST, 3, json!({
                        "name": "Rust",
                        "slug": "rust",
                        "color": "#ff5500",
                        "status": "active",
                        "createdAt": CREATED,
                        "updatedAt": UPDATED
                    })),
                    change("prompt", PROMPT_ID, 4, json!({
                        "title": "Prompt remoto",
                        "body": body,
                        "categorySyncId": CAT_CHILD,
                        "tags": ["Rust"],
                        "isFavorite": true,
                        "status": "active",
                        "currentVersionNumber": 1,
                        "createdAt": CREATED,
                        "updatedAt": UPDATED
                    })),
                    change("prompt_tag", LINK_ID, 6, json!({
                        "promptSyncId": PROMPT_ID,
                        "tagSyncId": TAG_RUST,
                        "assignedAt": CREATED
                    }))
                ],
                "cursor": "cursor-pull",
                "hasMore": false
            }),
        )],
        true,
    )
    .await;

    let result = h.sync.sync_now().await.expect("pull");
    assert_eq!(result.accepted.0, "0");
    assert_eq!(result.applied.0, "6");
    assert_eq!(result.skipped.0, "0");
    assert!(result.conflicts.is_empty());

    let parent_id: i64 = sqlx::query_scalar("SELECT id FROM category WHERE sync_id = ?1")
        .bind(CAT_PARENT)
        .fetch_one(h.db.pool())
        .await
        .expect("padre");
    let child_id: i64 = sqlx::query_scalar("SELECT id FROM category WHERE sync_id = ?1")
        .bind(CAT_CHILD)
        .fetch_one(h.db.pool())
        .await
        .expect("hijo");
    let parent_path: String = sqlx::query_scalar("SELECT path FROM category WHERE id = ?1")
        .bind(parent_id)
        .fetch_one(h.db.pool())
        .await
        .expect("path padre");
    let child_path: String = sqlx::query_scalar("SELECT path FROM category WHERE id = ?1")
        .bind(child_id)
        .fetch_one(h.db.pool())
        .await
        .expect("path hijo");
    assert_eq!(parent_path, format!("/{parent_id}/"));
    assert_eq!(child_path, format!("/{parent_id}/{child_id}/"));

    let prompt = sqlx::query(
        "SELECT id, title, body_preview, category_id, is_favorite, current_version_number,
                status, rev, deleted_at
         FROM prompt WHERE sync_id = ?1",
    )
    .bind(PROMPT_ID)
    .fetch_one(h.db.pool())
    .await
    .expect("prompt remoto");
    let prompt_id: i64 = prompt.get("id");
    assert_eq!(prompt.get::<String, _>("title"), "Prompt remoto");
    assert_eq!(prompt.get::<String, _>("body_preview"), body);
    assert_eq!(prompt.get::<Option<i64>, _>("category_id"), Some(child_id));
    assert_eq!(prompt.get::<i64, _>("is_favorite"), 1);
    assert_eq!(prompt.get::<i64, _>("current_version_number"), 1);
    assert_eq!(prompt.get::<String, _>("status"), "active");
    assert_eq!(prompt.get::<i64, _>("rev"), 4);
    assert_eq!(prompt.get::<Option<String>, _>("deleted_at"), None);

    let version = sqlx::query(
        "SELECT prompt_id, title, body, body_size, token_estimate, change_kind, editor_note
         FROM prompt_version WHERE sync_id = ?1",
    )
    .bind(VERSION_ID)
    .fetch_one(h.db.pool())
    .await
    .expect("versión remota");
    assert_eq!(version.get::<i64, _>("prompt_id"), prompt_id);
    assert_eq!(version.get::<String, _>("title"), "Prompt remoto");
    assert_eq!(version.get::<String, _>("body"), body);
    assert_eq!(version.get::<i64, _>("body_size"), body.len() as i64);
    assert_eq!(version.get::<i64, _>("token_estimate"), 12);
    assert_eq!(version.get::<String, _>("change_kind"), "initial");
    assert_eq!(version.get::<Option<String>, _>("editor_note"), None);

    let tag = sqlx::query(
        "SELECT id, usage_count, color, status, deleted_at FROM tag WHERE sync_id = ?1",
    )
    .bind(TAG_RUST)
    .fetch_one(h.db.pool())
    .await
    .expect("tag remoto");
    let tag_id: i64 = tag.get("id");
    assert_eq!(tag.get::<i64, _>("usage_count"), 1);
    assert_eq!(
        tag.get::<Option<String>, _>("color").as_deref(),
        Some("#ff5500")
    );
    assert_eq!(tag.get::<String, _>("status"), "active");
    assert_eq!(tag.get::<Option<String>, _>("deleted_at"), None);

    let link_prompt: i64 = sqlx::query_scalar(
        "SELECT prompt_id FROM prompt_tag WHERE sync_id = ?1 AND tag_id = ?2 AND deleted_at IS NULL",
    )
    .bind(LINK_ID)
    .bind(tag_id)
    .fetch_one(h.db.pool())
    .await
    .expect("enlace prompt_tag");
    assert_eq!(link_prompt, prompt_id);

    let hits = h
        .search
        .search(promptvault_lib::dto::SearchQuery {
            text: Some("remoto".to_string()),
            limit: None,
            offset: None,
        })
        .await
        .expect("búsqueda FTS");
    assert_eq!(hits.items.len(), 1);
    assert_eq!(hits.items[0].id.0, prompt_id.to_string());

    let state =
        sqlx::query("SELECT cursor, last_sync_at, last_error FROM sync_state WHERE singleton = 1")
            .fetch_one(h.db.pool())
            .await
            .expect("estado");
    assert_eq!(
        state.get::<Option<String>, _>("cursor").as_deref(),
        Some("cursor-pull")
    );
    assert!(state.get::<Option<String>, _>("last_sync_at").is_some());
    assert_eq!(state.get::<Option<String>, _>("last_error"), None);
}

#[tokio::test]
async fn pull_excluye_conflicto_local_y_colisiones_y_cuenta_payloads_invalidos() {
    const REMOTE_TAG_COLLISION: &str = "01ARZ3NDEKTSV4RRFFQ69G5TA2";
    const REMOTE_TAG_NEW: &str = "01ARZ3NDEKTSV4RRFFQ69G5TA3";
    const REMOTE_INVALID_PROMPT: &str = "01ARZ3NDEKTSV4RRFFQ69G5PA2";
    const REMOTE_VERSION: &str = "01ARZ3NDEKTSV4RRFFQ69G5VE2";
    const REMOTE_UNKNOWN: &str = "01ARZ3NDEKTSV4RRFFQ69G5PA3";
    const CONFLICT_OP: &str = "01ARZ3NDEKTSV4RRFFQ69G5OP1";
    const CREATED: &str = "2026-01-06T10:00:00Z";

    let h = setup_with_session(Vec::new(), true).await;
    let prompt = h
        .writer
        .create(prompt_input("Original local", "Cuerpo original", &["Rust"]))
        .await
        .expect("crear prompt local");
    let local_prompt_sync: String = sqlx::query_scalar("SELECT sync_id FROM prompt WHERE id = ?1")
        .bind(prompt.id)
        .fetch_one(h.db.pool())
        .await
        .expect("sync_id local");
    let local_tag_sync: String = sqlx::query_scalar("SELECT sync_id FROM tag WHERE name = 'Rust'")
        .fetch_one(h.db.pool())
        .await
        .expect("tag local");
    let local_version_body: String = sqlx::query_scalar(
        "SELECT body FROM prompt_version WHERE prompt_id = ?1 AND version_number = 1",
    )
    .bind(prompt.id)
    .fetch_one(h.db.pool())
    .await
    .expect("versión local");

    sqlx::query("DELETE FROM outbox")
        .execute(h.db.pool())
        .await
        .expect("limpiar outbox");
    sqlx::query(
        "INSERT INTO outbox
            (op_id, entity_type, entity_sync_id, rev, deleted_at, payload,
             state, attempt_count, last_error, created_at, updated_at)
         VALUES (?1, 'prompt', ?2, 2, NULL, '{}', 'failed', 1,
                 'conflict:body_diverged', ?3, ?3)",
    )
    .bind(CONFLICT_OP)
    .bind(&local_prompt_sync)
    .bind(CREATED)
    .execute(h.db.pool())
    .await
    .expect("conflicto local");

    h.transport
        .responses
        .lock()
        .expect("lock")
        .push_back(respond(
            200,
            json!({
                "changes": [
                    change("prompt", &local_prompt_sync, 50, json!({
                        "title": "Título pisado",
                        "body": "Cuerpo pisado",
                        "isFavorite": false,
                        "status": "active",
                        "currentVersionNumber": 9,
                        "updatedAt": CREATED
                    })),
                    change("prompt", REMOTE_INVALID_PROMPT, 51, json!({
                        "title": "",
                        "body": ""
                    })),
                    change("tag", REMOTE_TAG_COLLISION, 52, json!({
                        "name": "Rust",
                        "slug": "rust",
                        "status": "active",
                        "createdAt": CREATED,
                        "updatedAt": CREATED
                    })),
                    change("tag", REMOTE_TAG_NEW, 53, json!({
                        "name": "SQL",
                        "slug": "sql",
                        "color": "#00ff00",
                        "status": "active",
                        "createdAt": CREATED,
                        "updatedAt": CREATED
                    })),
                    change("prompt_version", REMOTE_VERSION, 54, json!({
                        "promptSyncId": &local_prompt_sync,
                        "versionNumber": 1,
                        "title": "Versión remota",
                        "body": "Cuerpo remoto que no debe pisar",
                        "bodySize": 29,
                        "tokenEstimate": 6,
                        "changeKind": "edit",
                        "createdAt": CREATED
                    })),
                    change("prompt", REMOTE_UNKNOWN, 55, json!({}))
                ],
                "cursor": "cursor-skip",
                "hasMore": false
            }),
        ));
    // Tombstone de un prompt inexistente: se reemplaza el último cambio por
    // un borrado lógico real.
    {
        let mut responses = h.transport.responses.lock().expect("lock");
        let mut body: Value =
            serde_json::from_slice(&responses[0].as_ref().expect("ok").body).expect("JSON");
        body["changes"][5] = json!({
            "entityType": "prompt",
            "syncId": REMOTE_UNKNOWN,
            "serverRev": 55,
            "deletedAt": CREATED,
            "payload": {}
        });
        *responses = vec![respond(200, body)].into();
    }

    let result = h.sync.sync_now().await.expect("sync con descartes");
    assert_eq!(result.applied.0, "1");
    assert_eq!(result.skipped.0, "5");
    assert_eq!(result.conflicts.len(), 1);
    assert_eq!(result.conflicts[0].sync_id, local_prompt_sync);
    assert_eq!(result.conflicts[0].local_rev.0, "2");
    assert_eq!(result.conflicts[0].remote_rev.0, "0");
    assert_eq!(result.conflicts[0].reason, "body_diverged");

    let local = sqlx::query("SELECT title, rev FROM prompt WHERE id = ?1")
        .bind(prompt.id)
        .fetch_one(h.db.pool())
        .await
        .expect("prompt local");
    assert_eq!(local.get::<String, _>("title"), "Original local");
    assert_eq!(local.get::<i64, _>("rev"), 1);

    let tag_rust: String = sqlx::query_scalar("SELECT sync_id FROM tag WHERE name = 'Rust'")
        .fetch_one(h.db.pool())
        .await
        .expect("tag Rust local");
    assert_eq!(tag_rust, local_tag_sync);
    let rust_usage: i64 = sqlx::query_scalar("SELECT usage_count FROM tag WHERE name = 'Rust'")
        .fetch_one(h.db.pool())
        .await
        .expect("uso Rust");
    assert_eq!(rust_usage, 1);
    let sql_usage: i64 = sqlx::query_scalar("SELECT usage_count FROM tag WHERE name = 'SQL'")
        .fetch_one(h.db.pool())
        .await
        .expect("uso SQL");
    assert_eq!(sql_usage, 0);

    let version_body: String = sqlx::query_scalar(
        "SELECT body FROM prompt_version WHERE prompt_id = ?1 AND version_number = 1",
    )
    .bind(prompt.id)
    .fetch_one(h.db.pool())
    .await
    .expect("versión local intacta");
    assert_eq!(version_body, local_version_body);

    let invalid_prompt: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM prompt WHERE sync_id = ?1")
        .bind(REMOTE_INVALID_PROMPT)
        .fetch_one(h.db.pool())
        .await
        .expect("prompt inválido");
    assert_eq!(invalid_prompt, 0);

    let status = h.sync.status().await.expect("status");
    assert_eq!(status.cursor.as_deref(), Some("cursor-skip"));
    assert_eq!(status.pending_ops.0, "1");
    assert_eq!(status.conflicts.0, "1");

    // El cambio de `sync_id` remoto del tag nuevo sí quedó guardado.
    let new_tag_sync: Option<String> =
        sqlx::query_scalar("SELECT sync_id FROM tag WHERE name = 'SQL'")
            .fetch_optional(h.db.pool())
            .await
            .expect("tag SQL");
    assert_eq!(new_tag_sync.as_deref(), Some(REMOTE_TAG_NEW));
}

#[tokio::test]
async fn pull_pagina_con_cursor_hasta_agotar_has_more() {
    const TAG_A: &str = "01ARZ3NDEKTSV4RRFFQ69G5TB1";
    const TAG_B: &str = "01ARZ3NDEKTSV4RRFFQ69G5TB2";
    const CREATED: &str = "2026-01-07T10:00:00Z";

    let h = setup_with_session(
        vec![
            respond(
                200,
                json!({
                    "changes": [
                        change("tag", TAG_A, 1, json!({
                            "name": "Alfa", "slug": "alfa", "status": "active",
                            "createdAt": CREATED, "updatedAt": CREATED
                        }))
                    ],
                    "cursor": "c1",
                    "hasMore": true
                }),
            ),
            respond(
                200,
                json!({
                    "changes": [
                        change("tag", TAG_B, 2, json!({
                            "name": "Beta", "slug": "beta", "status": "active",
                            "createdAt": CREATED, "updatedAt": CREATED
                        }))
                    ],
                    "cursor": "c2",
                    "hasMore": false
                }),
            ),
        ],
        true,
    )
    .await;

    let result = h.sync.sync_now().await.expect("pull paginado");
    assert_eq!(result.applied.0, "2");
    let requests = h.transport.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests[0].url,
        "https://api.promptvault.test/v1/sync/pull?limit=100"
    );
    assert_eq!(
        requests[1].url,
        "https://api.promptvault.test/v1/sync/pull?cursor=c1&limit=100"
    );
    let cursor: Option<String> =
        sqlx::query_scalar("SELECT cursor FROM sync_state WHERE singleton = 1")
            .fetch_one(h.db.pool())
            .await
            .expect("cursor");
    assert_eq!(cursor.as_deref(), Some("c2"));
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tag")
        .fetch_one(h.db.pool())
        .await
        .expect("tags");
    assert_eq!(count, 2);
}

#[tokio::test]
async fn sync_sin_sesion_falla_autorizado_y_registra_ultimo_error() {
    let h = setup_with_session(Vec::new(), false).await;
    let error = h.sync.sync_now().await.expect_err("sin sesión");
    assert_eq!(error.kind, ErrorKind::Unauthorized);
    assert_eq!(error.code, "auth.unauthorized");
    assert!(h.transport.requests().is_empty());
    let status = h.sync.status().await.expect("status");
    assert_eq!(status.last_error.as_deref(), Some("auth.unauthorized"));
}

#[tokio::test]
async fn error_de_red_en_push_marca_operaciones_fallidas_y_guarda_ultimo_error() {
    let h = setup_with_session(
        vec![Err(AppError::network("network.unreachable", "sin red"))],
        true,
    )
    .await;
    h.writer
        .create(prompt_input("Offline", "Cuerpo", &[]))
        .await
        .expect("crear prompt");
    let ops = SqliteOutboxRepo
        .list_pending(h.db.pool(), 100)
        .await
        .expect("outbox");
    assert_eq!(ops.len(), 2);

    let error = h.sync.sync_now().await.expect_err("sin red");
    assert_eq!(error.kind, ErrorKind::Network);
    assert_eq!(error.code, "network.unreachable");
    for op in &ops {
        let (state, last_error, attempts) = outbox_row(&h, &op.op_id).await;
        assert_eq!(state, "failed");
        assert_eq!(last_error.as_deref(), Some("network.unreachable"));
        assert_eq!(attempts, 1);
    }
    let requests = h.transport.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].method, HttpMethod::Post);
    let status = h.sync.status().await.expect("status");
    assert_eq!(status.last_error.as_deref(), Some("network.unreachable"));
    assert_eq!(status.cursor, None);
}

#[tokio::test]
async fn aplicar_lote_guarda_cursor_y_omite_excluidos_en_la_misma_transaccion() {
    const TAG: &str = "01ARZ3NDEKTSV4RRFFQ69G5TC1";
    const CREATED: &str = "2026-01-08T10:00:00Z";
    let h = setup_with_session(Vec::new(), true).await;
    let changes = vec![promptvault_lib::repositories::RemoteSyncChange {
        entity_type: promptvault_lib::domain::sync::SyncEntityType::Tag,
        sync_id: TAG.to_string(),
        server_rev: 9,
        deleted_at: None,
        payload: json!({
            "name": "Gamma", "slug": "gamma", "status": "active",
            "createdAt": CREATED, "updatedAt": CREATED
        }),
    }];
    let batch = promptvault_lib::repositories::SyncApplyBatch {
        changes: &changes,
        excluded: &[],
        cursor: "batch-cursor",
        applied_at: CREATED,
    };
    let report = promptvault_lib::repositories::sqlite::SqliteSyncApplyRepo
        .apply_batch(h.db.pool(), batch)
        .await
        .expect("aplicar lote");
    assert_eq!(report.applied, 1);
    assert_eq!(report.skipped, 0);
    let cursor: Option<String> =
        sqlx::query_scalar("SELECT cursor FROM sync_state WHERE singleton = 1")
            .fetch_one(h.db.pool())
            .await
            .expect("cursor");
    assert_eq!(cursor.as_deref(), Some("batch-cursor"));
    let exists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tag WHERE sync_id = ?1")
        .bind(TAG)
        .fetch_one(h.db.pool())
        .await
        .expect("tag");
    assert_eq!(exists, 1);
}

#[tokio::test]
async fn pull_con_cursor_estancado_falla_antes_de_aplicar_la_pagina() {
    const TAG_A: &str = "01ARZ3NDEKTSV4RRFFQ69G5TD1";
    const TAG_B: &str = "01ARZ3NDEKTSV4RRFFQ69G5TD2";
    const CREATED: &str = "2026-01-09T10:00:00Z";

    let h = setup_with_session(
        vec![
            respond(
                200,
                json!({
                    "changes": [
                        change("tag", TAG_A, 1, json!({
                            "name": "Alfa", "slug": "alfa", "status": "active",
                            "createdAt": CREATED, "updatedAt": CREATED
                        }))
                    ],
                    "cursor": "c1",
                    "hasMore": true
                }),
            ),
            respond(
                200,
                json!({
                    "changes": [
                        change("tag", TAG_B, 2, json!({
                            "name": "Beta", "slug": "beta", "status": "active",
                            "createdAt": CREATED, "updatedAt": CREATED
                        }))
                    ],
                    "cursor": "c1",
                    "hasMore": true
                }),
            ),
        ],
        true,
    )
    .await;

    let error = h.sync.sync_now().await.expect_err("cursor estancado");
    assert_eq!(error.kind, ErrorKind::Network);
    assert_eq!(error.code, "network.invalid_response");

    // La primera página se aplicó y persistió su cursor; la segunda se
    // rechaza antes de tocar la base.
    let first: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tag WHERE sync_id = ?1")
        .bind(TAG_A)
        .fetch_one(h.db.pool())
        .await
        .expect("tag A");
    assert_eq!(first, 1);
    let second: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tag WHERE sync_id = ?1")
        .bind(TAG_B)
        .fetch_one(h.db.pool())
        .await
        .expect("tag B");
    assert_eq!(second, 0);
    let cursor: Option<String> =
        sqlx::query_scalar("SELECT cursor FROM sync_state WHERE singleton = 1")
            .fetch_one(h.db.pool())
            .await
            .expect("cursor");
    assert_eq!(cursor.as_deref(), Some("c1"));
    assert_eq!(h.transport.requests().len(), 2);
    let status = h.sync.status().await.expect("status");
    assert_eq!(
        status.last_error.as_deref(),
        Some("network.invalid_response")
    );
}

#[tokio::test]
async fn error_sin_sobre_del_api_en_pull_no_se_mapea_a_not_found_de_catalogo() {
    let h = setup_with_session(
        vec![Ok(HttpResponse {
            status: 404,
            retry_after: None,
            body: b"{}".to_vec(),
        })],
        true,
    )
    .await;

    let error = h.sync.sync_now().await.expect_err("404 sin sobre");
    assert_eq!(error.kind, ErrorKind::Network);
    assert_eq!(error.code, "service.unavailable");
}
