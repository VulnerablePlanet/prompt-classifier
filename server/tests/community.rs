mod common;

use axum::http::{header, StatusCode};
use common::*;
use promptvault_server::Config;
use serde_json::{json, Value};

fn ulid() -> String {
    promptvault_server::ids::new_ulid()
}

fn publish_body(
    local_sync_id: &str,
    version: i64,
    title: &str,
    body: &str,
    tags: &[&str],
    category: Option<&str>,
    license: &str,
) -> Value {
    json!({
        "localSyncId": local_sync_id,
        "versionNumber": version,
        "title": title,
        "body": body,
        "tags": tags,
        "category": category,
        "license": license,
    })
}

async fn publish(app: &TestApp, token: &str, body: Value) -> TestResponse {
    app.request("POST", "/v1/community/prompts", Some(token), Some(body))
        .await
}

async fn start(pool: sqlx::PgPool, email: &str) -> (TestApp, Session) {
    let app = TestApp::new(pool).await;
    let session = register_verify_login(&app, email, STRONG_PASSWORD).await;
    (app, session)
}

#[sqlx::test(migrations = "./migrations")]
async fn comunidad_exige_email_verificado_y_valida_publicacion(pool: sqlx::PgPool) {
    let (app, session) = start(pool, "autora@example.com").await;
    let local_id = ulid();

    let invalid_local = publish(
        &app,
        &session.access,
        publish_body("no-ulid", 1, "Título", "Cuerpo", &[], None, "CC0-1.0"),
    )
    .await;
    assert_eq!(invalid_local.status, StatusCode::BAD_REQUEST);
    assert_eq!(invalid_local.json["error"]["field"], "localSyncId");

    let invalid_version = publish(
        &app,
        &session.access,
        publish_body(&local_id, 0, "Título", "Cuerpo", &[], None, "CC0-1.0"),
    )
    .await;
    assert_eq!(invalid_version.status, StatusCode::BAD_REQUEST);
    assert_eq!(invalid_version.json["error"]["field"], "versionNumber");

    let empty_title = publish(
        &app,
        &session.access,
        publish_body(&local_id, 1, "   ", "Cuerpo", &[], None, "CC0-1.0"),
    )
    .await;
    assert_eq!(empty_title.status, StatusCode::BAD_REQUEST);
    assert_eq!(empty_title.json["error"]["field"], "title");

    let empty_body = publish(
        &app,
        &session.access,
        publish_body(&local_id, 1, "Título", " \n\t ", &[], None, "CC0-1.0"),
    )
    .await;
    assert_eq!(empty_body.status, StatusCode::BAD_REQUEST);
    assert_eq!(empty_body.json["error"]["field"], "body");

    let bad_license = publish(
        &app,
        &session.access,
        publish_body(&local_id, 1, "Título", "Cuerpo", &[], None, "GPL-3.0"),
    )
    .await;
    assert_eq!(bad_license.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_license.json["error"]["field"], "license");

    let bad_tags = publish(
        &app,
        &session.access,
        publish_body(&local_id, 1, "Título", "Cuerpo", &[""], None, "CC0-1.0"),
    )
    .await;
    assert_eq!(bad_tags.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_tags.json["error"]["field"], "tags");

    let too_many_tags: Vec<String> = (0..33).map(|i| format!("tag-{i}")).collect();
    let too_many_tags_ref: Vec<&str> = too_many_tags.iter().map(String::as_str).collect();
    let many_tags = publish(
        &app,
        &session.access,
        publish_body(
            &local_id,
            1,
            "Título",
            "Cuerpo",
            &too_many_tags_ref,
            None,
            "CC0-1.0",
        ),
    )
    .await;
    assert_eq!(many_tags.status, StatusCode::BAD_REQUEST);
    assert_eq!(many_tags.json["error"]["field"], "tags");

    // Sin email verificado no se publica.
    sqlx::query("UPDATE users SET email_verified_at = NULL WHERE id = $1")
        .bind(&session.user_id)
        .execute(&app.pool)
        .await
        .expect("quitar verificación");
    let unverified = publish(
        &app,
        &session.access,
        publish_body(&local_id, 1, "Título", "Cuerpo", &[], None, "CC0-1.0"),
    )
    .await;
    assert_eq!(unverified.status, StatusCode::FORBIDDEN);
    assert_eq!(unverified.json["error"]["code"], "auth.email_not_verified");

    let unauth = app
        .request(
            "POST",
            "/v1/community/prompts",
            None,
            Some(publish_body(
                &local_id,
                1,
                "Título",
                "Cuerpo",
                &[],
                None,
                "CC0-1.0",
            )),
        )
        .await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "./migrations")]
async fn publicacion_duplicada_y_cuota_diaria(pool: sqlx::PgPool) {
    let config = Config {
        daily_publish_quota: 1,
        ..Config::default()
    };
    let app = TestApp::with_config(pool, config).await;
    let session = register_verify_login(&app, "cuota@example.com", STRONG_PASSWORD).await;
    let local_id = ulid();

    let first = publish(
        &app,
        &session.access,
        publish_body(
            &local_id,
            1,
            "Resumen de correo",
            "Genera un resumen claro del hilo de correo con viñetas.",
            &["correo", "resumen", "correo"],
            Some("Productividad"),
            "CC0-1.0",
        ),
    )
    .await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.raw);
    assert_eq!(
        first
            .headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
    let id = first.json["id"].as_str().expect("id").to_string();
    assert_eq!(id.len(), 26);
    assert_eq!(first.json["status"], "published");
    assert_eq!(first.json["copyCount"], 0);
    assert_eq!(first.json["currentVersionNumber"], 1);
    assert_eq!(first.json["category"], "Productividad");
    // Seudónimo: nunca expone el email.
    let author_name = first.json["authorName"].as_str().expect("authorName");
    assert!(author_name.starts_with("Usuario "));
    assert!(!author_name.contains('@'));
    assert!(!first.raw.contains("cuota@example.com"));
    // Tags deduplicados.
    assert_eq!(
        first.json["tags"]
            .as_array()
            .expect("tags")
            .iter()
            .filter(|tag| tag.as_str() == Some("correo"))
            .count(),
        1
    );

    // Misma versión de origen: duplicado explícito (409) antes de la cuota.
    let duplicate = publish(
        &app,
        &session.access,
        publish_body(&local_id, 1, "Otro título", "Otro cuerpo", &[], None, "MIT"),
    )
    .await;
    assert_eq!(duplicate.status, StatusCode::CONFLICT);
    assert_eq!(
        duplicate.json["error"]["code"],
        "community.already_published"
    );

    // Nueva versión del mismo prompt sí cuenta para la cuota (ya agotada).
    let over_quota = publish(
        &app,
        &session.access,
        publish_body(
            &local_id,
            2,
            "Resumen de correo v2",
            "Genera un resumen aún más breve del hilo.",
            &["correo"],
            Some("Productividad"),
            "CC0-1.0",
        ),
    )
    .await;
    assert_eq!(over_quota.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(over_quota.json["error"]["code"], "community.publish_quota");
    assert!(over_quota.headers.contains_key(header::RETRY_AFTER));

    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM community_prompts")
        .fetch_one(&app.pool)
        .await
        .expect("contar prompts");
    assert_eq!(total, 1);
}

#[sqlx::test(migrations = "./migrations")]
async fn catalogo_lista_busca_filtra_y_pagina(pool: sqlx::PgPool) {
    let (app, session) = start(pool, "catalogo@example.com").await;

    let p1 = publish(
        &app,
        &session.access,
        publish_body(
            &ulid(),
            1,
            "Resumen de correo",
            "Genera un resumen claro del hilo de correo con viñetas.",
            &["correo", "resumen"],
            Some("Productividad"),
            "CC0-1.0",
        ),
    )
    .await;
    let p2 = publish(
        &app,
        &session.access,
        publish_body(
            &ulid(),
            1,
            "Debug SQL",
            "Analiza consultas SQL lentas con 100% de precisión en tablas _privadas.",
            &["sql", "debug"],
            Some("Programación"),
            "MIT",
        ),
    )
    .await;
    let p3 = publish(
        &app,
        &session.access,
        publish_body(
            &ulid(),
            1,
            "Poema corto",
            "Escribe un poema sobre el mar en cuatro versos.",
            &["creativo"],
            Some("Creatividad"),
            "CC-BY-4.0",
        ),
    )
    .await;
    assert_eq!(p1.status, StatusCode::CREATED);
    assert_eq!(p2.status, StatusCode::CREATED);
    assert_eq!(p3.status, StatusCode::CREATED);
    let p1_id = p1.json["id"].as_str().expect("p1").to_string();
    let p2_id = p2.json["id"].as_str().expect("p2").to_string();
    let p3_id = p3.json["id"].as_str().expect("p3").to_string();

    // Fechas deterministas: p1 más antiguo, p3 más reciente.
    for (id, hours) in [(&p1_id, 3), (&p2_id, 2), (&p3_id, 1)] {
        sqlx::query(&format!(
            "UPDATE community_prompts SET published_at = published_at - interval '{hours} hours' WHERE id = $1"
        ))
        .bind(id)
        .execute(&app.pool)
        .await
        .expect("ajustar published_at");
    }

    // Una copia para p1 → debe liderar popular.
    let copied = app
        .request(
            "POST",
            &format!("/v1/community/prompts/{p1_id}/copy"),
            Some(&session.access),
            Some(json!({ "clientEventId": "evt-popular" })),
        )
        .await;
    assert_eq!(copied.status, StatusCode::NO_CONTENT);

    // Listado reciente paginado (limit=2).
    let page1 = app
        .request("GET", "/v1/community/prompts?limit=2", None, None)
        .await;
    assert_eq!(page1.status, StatusCode::OK, "{}", page1.raw);
    let items1 = page1.json["items"].as_array().expect("items1");
    assert_eq!(items1.len(), 2);
    assert_eq!(items1[0]["id"], p3_id.as_str());
    assert_eq!(items1[1]["id"], p2_id.as_str());
    assert_eq!(items1[0]["license"], "CC-BY-4.0");
    assert_eq!(items1[1]["excerpt"], p2.json["excerpt"]);
    let cursor = page1.json["nextCursor"]
        .as_str()
        .expect("nextCursor")
        .to_string();

    let page2 = app
        .request(
            "GET",
            &format!("/v1/community/prompts?limit=2&cursor={cursor}"),
            None,
            None,
        )
        .await;
    assert_eq!(page2.status, StatusCode::OK);
    let items2 = page2.json["items"].as_array().expect("items2");
    assert_eq!(items2.len(), 1);
    assert_eq!(items2[0]["id"], p1_id.as_str());
    assert!(page2.json["nextCursor"].is_null());

    // Orden popular.
    let popular = app
        .request("GET", "/v1/community/prompts?sort=popular", None, None)
        .await;
    assert_eq!(popular.status, StatusCode::OK);
    assert_eq!(popular.json["items"][0]["id"], p1_id.as_str());
    assert_eq!(popular.json["items"][0]["copyCount"], 1);

    // Búsqueda por texto (case-insensitive) y relevancia.
    let search = app
        .request("GET", "/v1/community/prompts?q=SQL", None, None)
        .await;
    assert_eq!(search.status, StatusCode::OK);
    let search_items = search.json["items"].as_array().expect("search");
    assert_eq!(search_items.len(), 1);
    assert_eq!(search_items[0]["id"], p2_id.as_str());

    let relevance = app
        .request(
            "GET",
            "/v1/community/prompts?q=poema&sort=relevance",
            None,
            None,
        )
        .await;
    assert_eq!(relevance.status, StatusCode::OK);
    assert_eq!(relevance.json["items"][0]["id"], p3_id.as_str());

    // Comodines de LIKE escapados: '%' literal solo aparece en p2.
    let percent = app
        .request("GET", "/v1/community/prompts?q=%25", None, None)
        .await;
    assert_eq!(percent.status, StatusCode::OK);
    let percent_items = percent.json["items"].as_array().expect("percent");
    assert_eq!(percent_items.len(), 1);
    assert_eq!(percent_items[0]["id"], p2_id.as_str());

    let underscore = app
        .request("GET", "/v1/community/prompts?q=_privadas", None, None)
        .await;
    assert_eq!(underscore.status, StatusCode::OK);
    assert_eq!(underscore.json["items"].as_array().map(Vec::len), Some(1));

    // Filtros por tag y categoría.
    let by_tag = app
        .request("GET", "/v1/community/prompts?tag=sql", None, None)
        .await;
    assert_eq!(by_tag.status, StatusCode::OK);
    let tag_items = by_tag.json["items"].as_array().expect("tag");
    assert_eq!(tag_items.len(), 1);
    assert_eq!(tag_items[0]["id"], p2_id.as_str());
    assert_eq!(tag_items[0]["tags"], json!(["debug", "sql"]));

    let by_category = app
        .request(
            "GET",
            "/v1/community/prompts?category=Creatividad",
            None,
            None,
        )
        .await;
    assert_eq!(by_category.status, StatusCode::OK);
    let category_items = by_category.json["items"].as_array().expect("category");
    assert_eq!(category_items.len(), 1);
    assert_eq!(category_items[0]["id"], p3_id.as_str());

    // Validación de parámetros.
    let bad_sort = app
        .request("GET", "/v1/community/prompts?sort=aleatorio", None, None)
        .await;
    assert_eq!(bad_sort.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_sort.json["error"]["field"], "sort");

    let bad_limit = app
        .request("GET", "/v1/community/prompts?limit=51", None, None)
        .await;
    assert_eq!(bad_limit.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_limit.json["error"]["field"], "limit");

    let bad_cursor = app
        .request("GET", "/v1/community/prompts?cursor=roto", None, None)
        .await;
    assert_eq!(bad_cursor.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_cursor.json["error"]["field"], "cursor");

    // Un prompt oculto desaparece del listado y del detalle público.
    sqlx::query("UPDATE community_prompts SET status = 'hidden' WHERE id = $1")
        .bind(&p3_id)
        .execute(&app.pool)
        .await
        .expect("ocultar p3");
    let after_hide = app
        .request("GET", "/v1/community/prompts", None, None)
        .await;
    assert_eq!(after_hide.status, StatusCode::OK);
    let remaining = after_hide.json["items"].as_array().expect("remaining");
    assert_eq!(remaining.len(), 2);
    assert!(remaining.iter().all(|item| item["id"] != p3_id.as_str()));
    let hidden_detail = app
        .request("GET", &format!("/v1/community/prompts/{p3_id}"), None, None)
        .await;
    assert_eq!(hidden_detail.status, StatusCode::NOT_FOUND);
    assert_eq!(hidden_detail.json["error"]["code"], "community.not_found");
}

#[sqlx::test(migrations = "./migrations")]
async fn detalle_edicion_y_retirada_solo_por_el_autor(pool: sqlx::PgPool) {
    let (app, author) = start(pool, "autor@example.com").await;
    let other = register_verify_login(&app, "otro@example.com", STRONG_PASSWORD).await;
    let local_id = ulid();

    let created = publish(
        &app,
        &author.access,
        publish_body(
            &local_id,
            1,
            "Título original",
            "Cuerpo en texto plano con <etiquetas> que el cliente escapa.",
            &["viejo"],
            Some("General"),
            "CC0-1.0",
        ),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED);
    let id = created.json["id"].as_str().expect("id").to_string();

    // Detalle público sin autenticación.
    let detail = app
        .request("GET", &format!("/v1/community/prompts/{id}"), None, None)
        .await;
    assert_eq!(detail.status, StatusCode::OK, "{}", detail.raw);
    assert_eq!(detail.json["body"], created.json["body"]);
    assert_eq!(detail.json["status"], "published");
    assert_eq!(detail.json["tags"], json!(["viejo"]));

    let missing = app
        .request(
            "GET",
            &format!("/v1/community/prompts/{}", ulid()),
            None,
            None,
        )
        .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);

    // Otro usuario no puede editar ni retirar (IDOR).
    let forbidden_patch = app
        .request(
            "PATCH",
            &format!("/v1/community/prompts/{id}"),
            Some(&other.access),
            Some(json!({ "title": "Secuestrado" })),
        )
        .await;
    assert_eq!(forbidden_patch.status, StatusCode::FORBIDDEN);
    assert_eq!(forbidden_patch.json["error"]["code"], "community.forbidden");

    let forbidden_delete = app
        .request(
            "DELETE",
            &format!("/v1/community/prompts/{id}"),
            Some(&other.access),
            None,
        )
        .await;
    assert_eq!(forbidden_delete.status, StatusCode::FORBIDDEN);
    assert_eq!(
        forbidden_delete.json["error"]["code"],
        "community.forbidden"
    );

    // Patch vacío y validaciones.
    let empty_patch = app
        .request(
            "PATCH",
            &format!("/v1/community/prompts/{id}"),
            Some(&author.access),
            Some(json!({})),
        )
        .await;
    assert_eq!(empty_patch.status, StatusCode::BAD_REQUEST);
    let bad_license = app
        .request(
            "PATCH",
            &format!("/v1/community/prompts/{id}"),
            Some(&author.access),
            Some(json!({ "license": "Apache-2.0" })),
        )
        .await;
    assert_eq!(bad_license.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_license.json["error"]["field"], "license");

    let patched = app
        .request(
            "PATCH",
            &format!("/v1/community/prompts/{id}"),
            Some(&author.access),
            Some(json!({
                "title": "Título corregido",
                "tags": ["nuevo", "segundo", "nuevo"],
                "license": "MIT",
            })),
        )
        .await;
    assert_eq!(patched.status, StatusCode::OK, "{}", patched.raw);
    assert_eq!(patched.json["title"], "Título corregido");
    assert_eq!(patched.json["license"], "MIT");
    assert_eq!(patched.json["tags"], json!(["nuevo", "segundo"]));
    // El cuerpo no cambia con un patch de metadatos.
    assert_eq!(patched.json["body"], created.json["body"]);

    // Patch y delete sobre id inexistente.
    let missing_patch = app
        .request(
            "PATCH",
            &format!("/v1/community/prompts/{}", ulid()),
            Some(&author.access),
            Some(json!({ "title": "X" })),
        )
        .await;
    assert_eq!(missing_patch.status, StatusCode::NOT_FOUND);
    let missing_delete = app
        .request(
            "DELETE",
            &format!("/v1/community/prompts/{}", ulid()),
            Some(&author.access),
            None,
        )
        .await;
    assert_eq!(missing_delete.status, StatusCode::NOT_FOUND);

    // Retirada por autor: tombstone lógico y 204 idempotente.
    let deleted = app
        .request(
            "DELETE",
            &format!("/v1/community/prompts/{id}"),
            Some(&author.access),
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let deleted_again = app
        .request(
            "DELETE",
            &format!("/v1/community/prompts/{id}"),
            Some(&author.access),
            None,
        )
        .await;
    assert_eq!(deleted_again.status, StatusCode::NO_CONTENT);

    let gone = app
        .request("GET", &format!("/v1/community/prompts/{id}"), None, None)
        .await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);
    let patch_removed = app
        .request(
            "PATCH",
            &format!("/v1/community/prompts/{id}"),
            Some(&author.access),
            Some(json!({ "title": "Tarde" })),
        )
        .await;
    assert_eq!(patch_removed.status, StatusCode::NOT_FOUND);

    let stored_status: String =
        sqlx::query_scalar("SELECT status FROM community_prompts WHERE id = $1")
            .bind(&id)
            .fetch_one(&app.pool)
            .await
            .expect("estado persistido");
    assert_eq!(stored_status, "removed");
    let removed_at_set: bool =
        sqlx::query_scalar("SELECT removed_at IS NOT NULL FROM community_prompts WHERE id = $1")
            .bind(&id)
            .fetch_one(&app.pool)
            .await
            .expect("removed_at");
    assert!(removed_at_set);

    // Tras retirar, la misma versión de origen se puede volver a publicar.
    let republished = publish(
        &app,
        &author.access,
        publish_body(
            &local_id,
            1,
            "Republicado",
            "Cuerpo nuevo",
            &[],
            None,
            "CC0-1.0",
        ),
    )
    .await;
    assert_eq!(
        republished.status,
        StatusCode::CREATED,
        "{}",
        republished.raw
    );
    assert_ne!(republished.json["id"], id.as_str());
}

#[sqlx::test(migrations = "./migrations")]
async fn copias_idempotentes_por_evento(pool: sqlx::PgPool) {
    let (app, author) = start(pool, "copias@example.com").await;
    let other = register_verify_login(&app, "lector@example.com", STRONG_PASSWORD).await;

    let created = publish(
        &app,
        &author.access,
        publish_body(
            &ulid(),
            1,
            "Prompt copiable",
            "Cuerpo del prompt para copiar.",
            &["util"],
            None,
            "CC0-1.0",
        ),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED);
    let id = created.json["id"].as_str().expect("id").to_string();
    let copy_path = format!("/v1/community/prompts/{id}/copy");

    let unauth = app
        .request(
            "POST",
            &copy_path,
            None,
            Some(json!({ "clientEventId": "evt-0" })),
        )
        .await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);

    let empty_event = app
        .request(
            "POST",
            &copy_path,
            Some(&other.access),
            Some(json!({ "clientEventId": "   " })),
        )
        .await;
    assert_eq!(empty_event.status, StatusCode::BAD_REQUEST);
    assert_eq!(empty_event.json["error"]["field"], "clientEventId");

    let long_event = "x".repeat(129);
    let huge_event = app
        .request(
            "POST",
            &copy_path,
            Some(&other.access),
            Some(json!({ "clientEventId": long_event })),
        )
        .await;
    assert_eq!(huge_event.status, StatusCode::BAD_REQUEST);
    assert_eq!(huge_event.json["error"]["field"], "clientEventId");

    let first = app
        .request(
            "POST",
            &copy_path,
            Some(&other.access),
            Some(json!({ "clientEventId": "evt-1" })),
        )
        .await;
    assert_eq!(first.status, StatusCode::NO_CONTENT);
    let replay = app
        .request(
            "POST",
            &copy_path,
            Some(&other.access),
            Some(json!({ "clientEventId": "evt-1" })),
        )
        .await;
    assert_eq!(replay.status, StatusCode::NO_CONTENT);

    let detail = app
        .request("GET", &format!("/v1/community/prompts/{id}"), None, None)
        .await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.json["copyCount"], 1);

    // Otro evento del mismo usuario incrementa.
    let second = app
        .request(
            "POST",
            &copy_path,
            Some(&other.access),
            Some(json!({ "clientEventId": "evt-2" })),
        )
        .await;
    assert_eq!(second.status, StatusCode::NO_CONTENT);
    // El autor copiando con el mismo event id cuenta como evento propio.
    let author_copy = app
        .request(
            "POST",
            &copy_path,
            Some(&author.access),
            Some(json!({ "clientEventId": "evt-1" })),
        )
        .await;
    assert_eq!(author_copy.status, StatusCode::NO_CONTENT);
    let detail = app
        .request("GET", &format!("/v1/community/prompts/{id}"), None, None)
        .await;
    assert_eq!(detail.json["copyCount"], 3);

    let events: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM community_copy_events WHERE community_prompt_id = $1",
    )
    .bind(&id)
    .fetch_one(&app.pool)
    .await
    .expect("contar eventos");
    assert_eq!(events, 3);

    let missing_copy = app
        .request(
            "POST",
            &format!("/v1/community/prompts/{}/copy", ulid()),
            Some(&other.access),
            Some(json!({ "clientEventId": "evt-x" })),
        )
        .await;
    assert_eq!(missing_copy.status, StatusCode::NOT_FOUND);
    assert_eq!(missing_copy.json["error"]["code"], "community.not_found");

    // Ocultar impide nuevas copias.
    sqlx::query("UPDATE community_prompts SET status = 'hidden' WHERE id = $1")
        .bind(&id)
        .execute(&app.pool)
        .await
        .expect("ocultar");
    let hidden_copy = app
        .request(
            "POST",
            &copy_path,
            Some(&other.access),
            Some(json!({ "clientEventId": "evt-oculto" })),
        )
        .await;
    assert_eq!(hidden_copy.status, StatusCode::NOT_FOUND);
}
