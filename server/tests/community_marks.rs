//! Guardados, estrellas y colecciones personales (ADR-046).
mod common;

use axum::http::{header, StatusCode};
use common::*;
use promptvault_server::Config;
use serde_json::{json, Value};

async fn publish(app: &TestApp, session: &Session, title: &str) -> String {
    let response = app
        .request(
            "POST",
            "/v1/community/prompts",
            Some(&session.access),
            Some(json!({
                "localSyncId": promptvault_server::ids::new_ulid(),
                "versionNumber": 1,
                "title": title,
                "body": format!("Cuerpo secreto de {title}"),
                "tags": ["uno"],
                "license": "CC-BY-4.0",
            })),
        )
        .await;
    assert_eq!(response.status, StatusCode::CREATED, "{}", response.raw);
    response.json["id"].as_str().expect("id").to_string()
}

async fn mark(app: &TestApp, method: &str, id: &str, kind: &str, token: &str) -> TestResponse {
    let path = format!("/v1/community/prompts/{id}/{kind}");
    app.request(method, &path, Some(token), None).await
}

async fn mine(app: &TestApp, session: &Session, collection: &str) -> Vec<Value> {
    let path = format!("/v1/me/community/{collection}");
    let response = app.request("GET", &path, Some(&session.access), None).await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.raw);
    response.json["items"].as_array().expect("items").clone()
}

fn ids(items: &[Value]) -> Vec<&str> {
    items
        .iter()
        .map(|item| item["id"].as_str().expect("id"))
        .collect()
}

#[sqlx::test(migrations = "./migrations")]
async fn guardar_y_estrella_son_independientes_e_idempotentes(pool: sqlx::PgPool) {
    let app = TestApp::new(pool).await;
    let author = register_verify_login(&app, "autora@example.com", STRONG_PASSWORD).await;
    let reader = register_verify_login(&app, "lector@example.com", STRONG_PASSWORD).await;
    let id = publish(&app, &author, "Prompt A").await;

    for _ in 0..2 {
        let saved = mark(&app, "PUT", &id, "save", &reader.access).await;
        assert_eq!(saved.status, StatusCode::OK, "{}", saved.raw);
        assert_eq!(
            saved.json,
            json!({ "saved": true, "starred": false, "starCount": 0 })
        );
    }
    assert_eq!(ids(&mine(&app, &reader, "saved").await), [id.as_str()]);
    assert!(mine(&app, &reader, "starred").await.is_empty());

    for _ in 0..2 {
        let starred = mark(&app, "PUT", &id, "star", &reader.access).await;
        assert_eq!(
            starred.json,
            json!({ "saved": true, "starred": true, "starCount": 1 })
        );
    }

    for _ in 0..2 {
        let unsaved = mark(&app, "DELETE", &id, "save", &reader.access).await;
        assert_eq!(
            unsaved.json,
            json!({ "saved": false, "starred": true, "starCount": 1 })
        );
    }
    assert!(mine(&app, &reader, "saved").await.is_empty());
    assert_eq!(ids(&mine(&app, &reader, "starred").await), [id.as_str()]);

    for _ in 0..2 {
        let unstarred = mark(&app, "DELETE", &id, "star", &reader.access).await;
        assert_eq!(
            unstarred.json,
            json!({ "saved": false, "starred": false, "starCount": 0 })
        );
    }
}

#[sqlx::test(migrations = "./migrations")]
async fn la_estrella_del_autor_no_suma(pool: sqlx::PgPool) {
    let app = TestApp::new(pool).await;
    let author = register_verify_login(&app, "autora@example.com", STRONG_PASSWORD).await;
    let id = publish(&app, &author, "Propio").await;

    let own = mark(&app, "PUT", &id, "star", &author.access).await;
    assert_eq!(
        own.json,
        json!({ "saved": false, "starred": true, "starCount": 0 })
    );
    assert_eq!(ids(&mine(&app, &author, "starred").await), [id.as_str()]);

    let removed = mark(&app, "DELETE", &id, "star", &author.access).await;
    assert_eq!(removed.json["starCount"], 0);
}

#[sqlx::test(migrations = "./migrations")]
async fn el_catalogo_incluye_las_marcas_solo_con_sesion(pool: sqlx::PgPool) {
    let app = TestApp::new(pool).await;
    let author = register_verify_login(&app, "autora@example.com", STRONG_PASSWORD).await;
    let reader = register_verify_login(&app, "lector@example.com", STRONG_PASSWORD).await;
    let popular = publish(&app, &author, "Valorado").await;
    let recent = publish(&app, &author, "Reciente").await;
    mark(&app, "PUT", &popular, "star", &reader.access).await;

    let anonymous = app
        .request("GET", "/v1/community/prompts?sort=stars", None, None)
        .await;
    let items = anonymous.json["items"].as_array().expect("items");
    assert_eq!(ids(items), [popular.as_str(), recent.as_str()]);
    assert_eq!(items[0]["starCount"], 1);
    assert!(items[0]["viewer"].is_null());

    let personal = app
        .request("GET", "/v1/community/prompts", Some(&reader.access), None)
        .await;
    assert_eq!(
        personal.headers.get(header::CACHE_CONTROL).expect("cache"),
        "no-store"
    );
    let items = personal.json["items"].as_array().expect("items");
    assert_eq!(ids(items), [recent.as_str(), popular.as_str()]);
    assert_eq!(
        items[1]["viewer"],
        json!({ "saved": false, "starred": true, "isAuthor": false })
    );

    let detail = app
        .request(
            "GET",
            &format!("/v1/community/prompts/{popular}"),
            Some(&author.access),
            None,
        )
        .await;
    assert_eq!(
        detail.json["viewer"],
        json!({ "saved": false, "starred": false, "isAuthor": true })
    );

    // Una sesión inválida no se confunde con una visita anónima.
    let expired = app
        .request("GET", "/v1/community/prompts", Some("caducado"), None)
        .await;
    assert_eq!(expired.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "./migrations")]
async fn lo_retirado_queda_no_disponible_y_se_puede_quitar(pool: sqlx::PgPool) {
    let app = TestApp::new(pool).await;
    let author = register_verify_login(&app, "autora@example.com", STRONG_PASSWORD).await;
    let reader = register_verify_login(&app, "lector@example.com", STRONG_PASSWORD).await;
    let id = publish(&app, &author, "Retirado").await;
    mark(&app, "PUT", &id, "save", &reader.access).await;

    app.request(
        "DELETE",
        &format!("/v1/community/prompts/{id}"),
        Some(&author.access),
        None,
    )
    .await;

    let items = mine(&app, &reader, "saved").await;
    assert_eq!(items[0]["status"], "unavailable");
    assert!(items[0]["prompt"].is_null());
    assert!(!items[0].to_string().contains("Retirado"));
    assert!(mine(&app, &author, "published").await.is_empty());

    let star = mark(&app, "PUT", &id, "star", &reader.access).await;
    assert_eq!(star.status, StatusCode::NOT_FOUND);
    let unsave = mark(&app, "DELETE", &id, "save", &reader.access).await;
    assert_eq!(unsave.status, StatusCode::OK);
    assert!(mine(&app, &reader, "saved").await.is_empty());
}

#[sqlx::test(migrations = "./migrations")]
async fn el_autor_ve_su_publicacion_oculta_y_los_demas_no(pool: sqlx::PgPool) {
    let app = TestApp::new(pool).await;
    let author = register_verify_login(&app, "autora@example.com", STRONG_PASSWORD).await;
    let reader = register_verify_login(&app, "lector@example.com", STRONG_PASSWORD).await;
    let id = publish(&app, &author, "Oculto").await;
    mark(&app, "PUT", &id, "star", &reader.access).await;
    sqlx::query("UPDATE community_prompts SET status = 'hidden' WHERE id = $1")
        .bind(&id)
        .execute(&app.pool)
        .await
        .expect("ocultar");

    let own = mine(&app, &author, "published").await;
    assert_eq!(own[0]["status"], "hidden");
    assert_eq!(own[0]["prompt"]["title"], "Oculto");
    // Quien lo valoró no se entera de que lo ocultó moderación.
    let starred = mine(&app, &reader, "starred").await;
    assert_eq!(starred[0]["status"], "unavailable");
    assert!(starred[0]["prompt"].is_null());
}

#[sqlx::test(migrations = "./migrations")]
async fn las_colecciones_paginan_y_son_privadas(pool: sqlx::PgPool) {
    let app = TestApp::new(pool).await;
    let author = register_verify_login(&app, "autora@example.com", STRONG_PASSWORD).await;
    let reader = register_verify_login(&app, "lector@example.com", STRONG_PASSWORD).await;
    let mut saved = Vec::new();
    for index in 0..3 {
        let id = publish(&app, &author, &format!("Prompt {index}")).await;
        mark(&app, "PUT", &id, "save", &reader.access).await;
        saved.insert(0, id);
    }

    let first = app
        .request(
            "GET",
            "/v1/me/community/saved?limit=2",
            Some(&reader.access),
            None,
        )
        .await;
    assert_eq!(
        ids(first.json["items"].as_array().expect("items")),
        saved[..2]
    );
    let cursor = first.json["nextCursor"].as_str().expect("cursor");
    let second = app
        .request(
            "GET",
            &format!("/v1/me/community/saved?limit=2&cursor={cursor}"),
            Some(&reader.access),
            None,
        )
        .await;
    assert_eq!(
        ids(second.json["items"].as_array().expect("items")),
        saved[2..]
    );
    assert!(second.json["nextCursor"].is_null());

    assert!(mine(&app, &author, "saved").await.is_empty());
    for path in ["published", "saved", "starred"] {
        let anonymous = app
            .request("GET", &format!("/v1/me/community/{path}"), None, None)
            .await;
        assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    }
    let bad_limit = app
        .request(
            "GET",
            "/v1/me/community/saved?limit=51",
            Some(&reader.access),
            None,
        )
        .await;
    assert_eq!(bad_limit.status, StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "./migrations")]
async fn permisos_y_objetivos_inexistentes(pool: sqlx::PgPool) {
    let app = TestApp::new(pool).await;
    let author = register_verify_login(&app, "autora@example.com", STRONG_PASSWORD).await;
    let id = publish(&app, &author, "Prompt").await;
    let unverified = register_verify_login(&app, "nuevo@example.com", STRONG_PASSWORD).await;
    let token = &unverified.access;
    sqlx::query("UPDATE users SET email_verified_at = NULL WHERE id = $1")
        .bind(&unverified.user_id)
        .execute(&app.pool)
        .await
        .expect("quitar verificación");

    // Guardar es privado; la estrella altera un contador público.
    let save = mark(&app, "PUT", &id, "save", token).await;
    assert_eq!(save.status, StatusCode::OK);
    let star = mark(&app, "PUT", &id, "star", token).await;
    assert_eq!(star.status, StatusCode::FORBIDDEN);
    assert_eq!(star.json["error"]["code"], "auth.email_not_verified");

    for kind in ["save", "star"] {
        let path = format!("/v1/community/prompts/{id}/{kind}");
        let anonymous = app.request("PUT", &path, None, None).await;
        assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
        let missing = mark(&app, "PUT", "no-existe", kind, &author.access).await;
        assert_eq!(missing.status, StatusCode::NOT_FOUND);
        assert_eq!(missing.json["error"]["code"], "community.not_found");
    }
}

#[sqlx::test(migrations = "./migrations")]
async fn borrar_la_cuenta_retira_sus_estrellas_y_la_exportacion_las_incluye(pool: sqlx::PgPool) {
    let app = TestApp::new(pool).await;
    let author = register_verify_login(&app, "autora@example.com", STRONG_PASSWORD).await;
    let reader = register_verify_login(&app, "lector@example.com", STRONG_PASSWORD).await;
    let id = publish(&app, &author, "Prompt").await;
    let own = publish(&app, &reader, "Del lector").await;
    mark(&app, "PUT", &id, "star", &reader.access).await;
    mark(&app, "PUT", &id, "save", &reader.access).await;
    mark(&app, "PUT", &own, "star", &reader.access).await;

    let export = app
        .request("POST", "/v1/me/export", Some(&reader.access), None)
        .await;
    let community = &export.json["community"];
    assert_eq!(community["saved"][0]["communityPromptId"], id.as_str());
    assert_eq!(community["starred"].as_array().map(Vec::len), Some(2));
    assert!(!export.raw.contains("Cuerpo secreto de Prompt"));

    let deleted = app
        .request("DELETE", "/v1/me", Some(&reader.access), None)
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.raw);
    let counts: Vec<i32> =
        sqlx::query_scalar("SELECT star_count FROM community_prompts ORDER BY id")
            .fetch_all(&app.pool)
            .await
            .expect("contadores");
    assert_eq!(counts, [0, 0]);
}

/// Con un bloqueo compartido previo al `UPDATE`, dos cuentas a la vez se
/// bloqueaban entre sí y una recibía un 500.
#[sqlx::test(migrations = "./migrations")]
async fn marcas_y_copias_simultaneas_no_se_bloquean(pool: sqlx::PgPool) {
    let app = TestApp::with_config(pool, Config::default()).await;
    let author = register_verify_login(&app, "autora@example.com", STRONG_PASSWORD).await;
    let id = publish(&app, &author, "Concurrido").await;
    let mut readers = Vec::new();
    for index in 0..4 {
        let email = format!("lector{index}@example.com");
        readers.push(register_verify_login(&app, &email, STRONG_PASSWORD).await);
    }

    for round in 0..10 {
        let copy_path = format!("/v1/community/prompts/{id}/copy");
        let copy = |reader: usize| {
            app.request(
                "POST",
                &copy_path,
                Some(&readers[reader].access),
                Some(json!({ "clientEventId": format!("copia-{round}") })),
            )
        };
        let (a, b, c, d) = tokio::join!(copy(0), copy(1), copy(2), copy(3));
        for response in [a, b, c, d] {
            assert_eq!(response.status, StatusCode::NO_CONTENT, "{}", response.raw);
        }
        let method = if round % 2 == 0 { "PUT" } else { "DELETE" };
        let star = |reader: usize| mark(&app, method, &id, "star", &readers[reader].access);
        let (a, b, c, d) = tokio::join!(star(0), star(1), star(2), star(3));
        for response in [a, b, c, d] {
            assert_eq!(response.status, StatusCode::OK, "{}", response.raw);
        }
    }

    let (stars, copies): (i32, i32) =
        sqlx::query_as("SELECT star_count, copy_count FROM community_prompts WHERE id = $1")
            .bind(&id)
            .fetch_one(&app.pool)
            .await
            .expect("contadores");
    assert_eq!((stars, copies), (0, 40));
}
