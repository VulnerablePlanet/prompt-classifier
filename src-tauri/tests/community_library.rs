//! Marcas, colecciones y puente entre catálogo y biblioteca local (D-43, D-46).

#![cfg(feature = "community")]

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use promptvault_lib::community::dto::{
    CommunityCollection, CommunityCollectionQuery, CommunityListQuery, CommunityMark,
    PublishLocalPromptInput, SetCommunityMarkInput,
};
use promptvault_lib::community::http::{
    ApiClient, HttpMethod, HttpRequest, HttpResponse, HttpTransport,
};
use promptvault_lib::community::library::{import_to_library, publish_local};
use promptvault_lib::community::service::CommunityService;
use promptvault_lib::community::tokens::MemoryTokenStore;
use promptvault_lib::dto::{CaptureSource, CreateCategoryInput, CreatePromptInput, IdString};
use promptvault_lib::errors::AppError;
use promptvault_lib::infrastructure::{clock::SystemClock, db::Database, migrator};
use promptvault_lib::services::{CategoryService, PromptReader, PromptWriter};
use serde_json::{json, Value};

const BASE: &str = "https://api.promptvault.test";
const PROMPT_ID: &str = "01ARZ3NDEKTSV4RRFFQ69G5FAC";

struct Recorded {
    method: HttpMethod,
    path: String,
    bearer: Option<String>,
    body: Value,
}

#[derive(Default)]
struct FakeServer {
    responses: Mutex<VecDeque<(u16, Value)>>,
    requests: Mutex<Vec<Recorded>>,
}

impl FakeServer {
    fn reply(&self, status: u16, body: Value) {
        self.responses
            .lock()
            .expect("lock")
            .push_back((status, body));
    }

    fn take_requests(&self) -> Vec<Recorded> {
        std::mem::take(&mut *self.requests.lock().expect("lock"))
    }
}

#[async_trait]
impl HttpTransport for FakeServer {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, AppError> {
        self.requests.lock().expect("lock").push(Recorded {
            method: request.method,
            path: request.url.trim_start_matches(BASE).to_string(),
            bearer: request.bearer,
            body: request
                .body
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or(Value::Null),
        });
        let next = self.responses.lock().expect("lock").pop_front();
        let Some((status, body)) = next else {
            return Err(AppError::network("network.unreachable", "sin respuesta"));
        };
        Ok(HttpResponse {
            status,
            retry_after: None,
            body: serde_json::to_vec(&body).expect("JSON"),
        })
    }
}

struct Harness {
    server: Arc<FakeServer>,
    community: CommunityService,
    db: Database,
    reader: PromptReader,
    writer: PromptWriter,
    categories: CategoryService,
    _dir: tempfile::TempDir,
}

async fn harness(signed_in: bool) -> Harness {
    let dir = tempfile::TempDir::new().expect("directorio temporal");
    let path = dir.path().join("library.db");
    let db = Database::open(&path).await.expect("abrir base");
    migrator::ensure_schema(db.pool(), &path, &SystemClock)
        .await
        .expect("migrar base");
    let server = Arc::new(FakeServer::default());
    let tokens = Arc::new(MemoryTokenStore::new());
    if signed_in {
        server.reply(
            200,
            json!({
                "accessToken": "acceso", "refreshToken": "refresco", "expiresIn": 900,
                "user": { "id": PROMPT_ID, "email": "ana@example.com",
                          "emailVerified": true, "createdAt": "2026-01-01T00:00:00Z" }
            }),
        );
        ApiClient::new(BASE, server.clone(), tokens.clone())
            .login("ana@example.com", "ClaveSegura123!")
            .await
            .expect("sesión");
        server.take_requests();
    }
    let clock = Arc::new(SystemClock);
    Harness {
        community: CommunityService::with_transport(BASE.to_string(), server.clone(), tokens),
        server,
        reader: PromptReader::new(db.clone()),
        writer: PromptWriter::new(db.clone(), clock.clone()),
        categories: CategoryService::new(db.clone(), clock),
        db,
        _dir: dir,
    }
}

fn summary() -> Value {
    json!({
        "id": PROMPT_ID, "title": "Resumen", "excerpt": "Resume", "authorName": "Usuario 01ARZ3ND",
        "tags": ["correo"], "license": "CC-BY-4.0", "copyCount": 3, "starCount": 7,
        "publishedAt": "2026-01-04T00:00:00Z",
        "viewer": { "saved": true, "starred": false, "isAuthor": false }
    })
}

fn prompt() -> Value {
    let mut value = summary();
    value["body"] = json!("Resume {{texto}}");
    value["category"] = json!("Trabajo");
    value["status"] = json!("published");
    value["currentVersionNumber"] = json!(2);
    value
}

#[tokio::test]
async fn el_catalogo_envia_la_sesion_solo_si_existe() {
    for signed_in in [false, true] {
        let h = harness(signed_in).await;
        h.server
            .reply(200, json!({ "items": [summary()], "nextCursor": null }));
        let page = h
            .community
            .list_prompts(CommunityListQuery {
                sort: Some("stars".to_string()),
                ..CommunityListQuery::default()
            })
            .await
            .expect("catálogo");
        assert_eq!(page.items[0].star_count.0, "7");
        assert!(page.items[0].viewer.expect("marcas").saved);
        let requests = h.server.take_requests();
        assert_eq!(requests[0].path, "/v1/community/prompts?sort=stars");
        assert_eq!(requests[0].bearer.is_some(), signed_in);
    }
}

#[tokio::test]
async fn las_marcas_usan_put_y_delete() {
    let h = harness(true).await;
    let state = json!({ "saved": true, "starred": true, "starCount": 8 });
    for (mark, active, method, segment) in [
        (CommunityMark::Save, true, HttpMethod::Put, "save"),
        (CommunityMark::Save, false, HttpMethod::Delete, "save"),
        (CommunityMark::Star, true, HttpMethod::Put, "star"),
        (CommunityMark::Star, false, HttpMethod::Delete, "star"),
    ] {
        h.server.reply(200, state.clone());
        let marks = h
            .community
            .set_mark(SetCommunityMarkInput {
                id: PROMPT_ID.to_string(),
                mark,
                active,
            })
            .await
            .expect("marca");
        assert_eq!(marks.star_count.0, "8");
        let requests = h.server.take_requests();
        assert_eq!(requests[0].method, method);
        assert_eq!(
            requests[0].path,
            format!("/v1/community/prompts/{PROMPT_ID}/{segment}")
        );
    }

    let invalid = h
        .community
        .set_mark(SetCommunityMarkInput {
            id: "../me".to_string(),
            mark: CommunityMark::Save,
            active: true,
        })
        .await
        .expect_err("id inválido");
    assert_eq!(invalid.code, "community.not_found");
    assert!(h.server.take_requests().is_empty());
}

#[tokio::test]
async fn las_colecciones_conservan_lo_no_disponible() {
    let h = harness(true).await;
    h.server.reply(
        200,
        json!({
            "items": [
                { "id": PROMPT_ID, "addedAt": "2026-01-05T00:00:00Z", "status": "published", "prompt": summary() },
                { "id": "01ARZ3NDEKTSV4RRFFQ69G5FAD", "addedAt": "2026-01-04T00:00:00Z", "status": "unavailable", "prompt": null }
            ],
            "nextCursor": "bzoy"
        }),
    );
    let page = h
        .community
        .list_collection(CommunityCollectionQuery {
            collection: CommunityCollection::Saved,
            cursor: Some("bzo=".to_string()),
        })
        .await
        .expect("guardados");
    assert_eq!(page.items.len(), 2);
    assert!(page.items[1].prompt.is_none());
    assert_eq!(page.next_cursor.as_deref(), Some("bzoy"));
    assert_eq!(
        h.server.take_requests()[0].path,
        "/v1/me/community/saved?cursor=bzo%3D"
    );
}

#[tokio::test]
async fn publicar_lee_la_version_vigente_de_la_biblioteca() {
    let h = harness(true).await;
    let category = h
        .categories
        .create(CreateCategoryInput {
            name: "Trabajo".to_string(),
            parent_id: None,
        })
        .await
        .expect("categoría");
    let local = h
        .writer
        .create(CreatePromptInput {
            title: Some("Mi prompt".to_string()),
            body: "Cuerpo local".to_string(),
            tags: vec!["uno".to_string()],
            category_id: Some(category.id),
            source: CaptureSource::Editor,
        })
        .await
        .expect("prompt local");
    let input = PublishLocalPromptInput {
        prompt_id: IdString::from(local.id),
        license: "MIT".to_string(),
    };

    h.server.reply(201, prompt());
    publish_local(&h.community, &h.db, &h.reader, input.clone())
        .await
        .expect("publicar");
    let requests = h.server.take_requests();
    assert_eq!(requests[0].path, "/v1/community/prompts");
    let body = &requests[0].body;
    assert_eq!(body["localSyncId"].as_str().map(str::len), Some(26));
    assert_eq!(body["versionNumber"], 1);
    assert_eq!(body["title"], "Mi prompt");
    assert_eq!(body["body"], "Cuerpo local");
    assert_eq!(body["tags"], json!(["uno"]));
    assert_eq!(body["category"], "Trabajo");
    assert_eq!(body["license"], "MIT");

    // Lo que está en la papelera no sale del dispositivo.
    h.writer.trash(&input.prompt_id).await.expect("papelera");
    let trashed = publish_local(&h.community, &h.db, &h.reader, input)
        .await
        .expect_err("papelera");
    assert_eq!(trashed.code, "prompt.trashed");
    assert!(h.server.take_requests().is_empty());
}

#[tokio::test]
async fn importar_guarda_la_atribucion_y_registra_la_copia() {
    let h = harness(true).await;
    h.server.reply(200, prompt());
    h.server.reply(204, Value::Null);
    let created = import_to_library(&h.community, &h.writer, PROMPT_ID)
        .await
        .expect("importar");

    let detail = h.reader.get(&created.id).await.expect("detalle local");
    assert_eq!(detail.title, "Resumen");
    assert_eq!(detail.body, "Resume {{texto}}");
    assert_eq!(detail.tags, ["correo"]);
    assert_eq!(detail.versions[0].change_kind, "import");
    assert_eq!(
        detail.versions[0].editor_note.as_deref(),
        Some("Usuario 01ARZ3ND · CC-BY-4.0 · community:01ARZ3NDEKTSV4RRFFQ69G5FAC")
    );
    let requests = h.server.take_requests();
    assert_eq!(
        requests[1].path,
        format!("/v1/community/prompts/{PROMPT_ID}/copy")
    );
}

#[tokio::test]
async fn importar_funciona_sin_sesion_y_si_falla_el_registro_de_la_copia() {
    let anonymous = harness(false).await;
    anonymous.server.reply(200, prompt());
    import_to_library(&anonymous.community, &anonymous.writer, PROMPT_ID)
        .await
        .expect("importar sin sesión");
    assert_eq!(anonymous.server.take_requests().len(), 1);

    let signed = harness(true).await;
    signed.server.reply(200, prompt());
    import_to_library(&signed.community, &signed.writer, PROMPT_ID)
        .await
        .expect("la copia local no depende del contador remoto");
}
