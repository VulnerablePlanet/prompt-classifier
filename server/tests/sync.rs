mod common;

use axum::http::StatusCode;
use common::*;
use serde_json::{json, Value};

fn op_id() -> String {
    promptvault_server::ids::new_ulid()
}

fn ulid() -> String {
    promptvault_server::ids::new_ulid()
}

fn prompt_payload(title: &str, body: &str, version: i64) -> Value {
    let ts = now_iso();
    json!({
        "title": title,
        "body": body,
        "categorySyncId": null,
        "tags": [],
        "isFavorite": false,
        "status": "active",
        "currentVersionNumber": version,
        "createdAt": ts,
        "updatedAt": ts,
    })
}

fn prompt_op(id: &str, sync_id: &str, rev: i64, title: &str, body: &str, version: i64) -> Value {
    json!({
        "opId": id,
        "entityType": "prompt",
        "syncId": sync_id,
        "rev": rev,
        "deletedAt": null,
        "updatedAt": now_iso(),
        "payload": prompt_payload(title, body, version),
    })
}

fn version_op(
    id: &str,
    sync_id: &str,
    prompt_sync_id: &str,
    version_number: i64,
    body: &str,
) -> Value {
    let ts = now_iso();
    json!({
        "opId": id,
        "entityType": "prompt_version",
        "syncId": sync_id,
        "rev": 1,
        "deletedAt": null,
        "updatedAt": ts,
        "payload": {
            "promptSyncId": prompt_sync_id,
            "versionNumber": version_number,
            "title": "Título",
            "body": body,
            "bodySize": body.len(),
            "tokenEstimate": 10,
            "changeKind": "create",
            "editorNote": null,
            "createdAt": ts,
        },
    })
}

async fn push(app: &TestApp, token: &str, device: &str, ops: Vec<Value>) -> TestResponse {
    app.request(
        "POST",
        "/v1/sync/push",
        Some(token),
        Some(json!({ "deviceId": device, "operations": ops })),
    )
    .await
}

async fn pull(app: &TestApp, token: &str, query: &str) -> TestResponse {
    let path = if query.is_empty() {
        "/v1/sync/pull".to_string()
    } else {
        format!("/v1/sync/pull?{query}")
    };
    app.request("GET", &path, Some(token), None).await
}

async fn start(pool: sqlx::PgPool, email: &str) -> (TestApp, Session) {
    let app = TestApp::new(pool).await;
    let session = register_verify_login(&app, email, STRONG_PASSWORD).await;
    (app, session)
}

#[sqlx::test(migrations = "./migrations")]
async fn sync_exige_email_verificado(pool: sqlx::PgPool) {
    let (app, session) = start(pool, "sinverificar@example.com").await;
    sqlx::query("UPDATE users SET email_verified_at = NULL WHERE id = $1")
        .bind(&session.user_id)
        .execute(&app.pool)
        .await
        .expect("quitar verificación");

    let prompt_id = ulid();
    let response = push(
        &app,
        &session.access,
        "device-1",
        vec![prompt_op(&op_id(), &prompt_id, 1, "T", "Cuerpo", 1)],
    )
    .await;
    assert_eq!(response.status, StatusCode::FORBIDDEN);
    assert_eq!(response.json["error"]["code"], "auth.email_not_verified");

    let unauth = app
        .request(
            "POST",
            "/v1/sync/push",
            None,
            Some(json!({ "deviceId": "device-1", "operations": [] })),
        )
        .await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "./migrations")]
async fn push_valida_estructura_del_lote(pool: sqlx::PgPool) {
    let (app, session) = start(pool, "validacion@example.com").await;
    let sync_id = ulid();

    let bad_device = push(
        &app,
        &session.access,
        "",
        vec![prompt_op(&op_id(), &sync_id, 1, "T", "Cuerpo", 1)],
    )
    .await;
    assert_eq!(bad_device.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_device.json["error"]["field"], "deviceId");

    let dup_op = op_id();
    let duplicated = push(
        &app,
        &session.access,
        "device-1",
        vec![
            prompt_op(&dup_op, &sync_id, 1, "T", "Cuerpo", 1),
            prompt_op(&dup_op, &ulid(), 1, "T2", "Cuerpo2", 1),
        ],
    )
    .await;
    assert_eq!(duplicated.status, StatusCode::BAD_REQUEST);
    assert_eq!(duplicated.json["error"]["field"], "operations[1].opId");

    let bad_rev = push(
        &app,
        &session.access,
        "device-1",
        vec![prompt_op(&op_id(), &sync_id, -1, "T", "Cuerpo", 1)],
    )
    .await;
    assert_eq!(bad_rev.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_rev.json["error"]["field"], "operations[0].rev");

    let bad_sync_id = push(
        &app,
        &session.access,
        "device-1",
        vec![prompt_op(&op_id(), "no-ulid", 1, "T", "Cuerpo", 1)],
    )
    .await;
    assert_eq!(bad_sync_id.status, StatusCode::BAD_REQUEST);

    let empty_body = push(
        &app,
        &session.access,
        "device-1",
        vec![prompt_op(&op_id(), &sync_id, 1, "T", "   ", 1)],
    )
    .await;
    assert_eq!(empty_body.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        empty_body.json["error"]["field"],
        "operations[0].payload.body"
    );

    let bad_version = push(
        &app,
        &session.access,
        "device-1",
        vec![prompt_op(&op_id(), &sync_id, 1, "T", "Cuerpo", 0)],
    )
    .await;
    assert_eq!(bad_version.status, StatusCode::BAD_REQUEST);

    let invalid_cursor = pull(&app, &session.access, "cursor=no-es-cursor").await;
    assert_eq!(invalid_cursor.status, StatusCode::BAD_REQUEST);
    assert_eq!(invalid_cursor.json["error"]["field"], "cursor");

    let invalid_limit = pull(&app, &session.access, "limit=201").await;
    assert_eq!(invalid_limit.status, StatusCode::BAD_REQUEST);
    assert_eq!(invalid_limit.json["error"]["field"], "limit");
}

#[sqlx::test(migrations = "./migrations")]
async fn push_idempotente_lww_y_pull_incremental(pool: sqlx::PgPool) {
    let (app, session) = start(pool, "lww@example.com").await;
    let prompt_sync = ulid();
    let create_op = op_id();

    let created = push(
        &app,
        &session.access,
        "device-a",
        vec![prompt_op(
            &create_op,
            &prompt_sync,
            1,
            "Original",
            "Cuerpo v1",
            1,
        )],
    )
    .await;
    assert_eq!(created.status, StatusCode::OK, "{}", created.raw);
    assert_eq!(created.json["conflicts"].as_array().map(Vec::len), Some(0));
    let accepted = created.json["accepted"].as_array().expect("accepted");
    assert_eq!(accepted.len(), 1);
    assert_eq!(accepted[0]["opId"], create_op.as_str());
    let first_server_rev = accepted[0]["serverRev"].as_i64().expect("serverRev");
    assert!(first_server_rev > 0);
    let cursor_after_create = created.json["cursor"].as_str().expect("cursor").to_string();

    // Reintento con el mismo op_id: mismo serverRev y sin avanzar el cursor.
    let replay = push(
        &app,
        &session.access,
        "device-a",
        vec![prompt_op(
            &create_op,
            &prompt_sync,
            1,
            "Original",
            "Cuerpo v1",
            1,
        )],
    )
    .await;
    assert_eq!(replay.status, StatusCode::OK);
    assert_eq!(
        replay.json["accepted"][0]["serverRev"].as_i64(),
        Some(first_server_rev)
    );
    assert_eq!(
        replay.json["cursor"].as_str().map(str::to_string),
        Some(cursor_after_create.clone())
    );

    // Edición secuencial desde el mismo dispositivo: nueva versión y rev.
    let update = push(
        &app,
        &session.access,
        "device-a",
        vec![prompt_op(
            &op_id(),
            &prompt_sync,
            2,
            "Actualizado",
            "Cuerpo v2",
            2,
        )],
    )
    .await;
    assert_eq!(update.status, StatusCode::OK, "{}", update.raw);
    let updated_server_rev = update.json["accepted"][0]["serverRev"]
        .as_i64()
        .expect("serverRev v2");
    assert!(updated_server_rev > first_server_rev);

    // Operación obsoleta desde otro dispositivo: aceptada pero no-op.
    let stale = push(
        &app,
        &session.access,
        "device-b",
        vec![prompt_op(
            &op_id(),
            &prompt_sync,
            1,
            "Original",
            "Cuerpo v1",
            1,
        )],
    )
    .await;
    assert_eq!(stale.status, StatusCode::OK);
    assert_eq!(stale.json["conflicts"].as_array().map(Vec::len), Some(0));
    assert_eq!(
        stale.json["accepted"][0]["serverRev"].as_i64(),
        Some(updated_server_rev)
    );

    // Pull incremental desde el cursor inicial hasta el último cambio.
    let pulled = pull(&app, &session.access, "").await;
    assert_eq!(pulled.status, StatusCode::OK, "{}", pulled.raw);
    let changes = pulled.json["changes"].as_array().expect("changes");
    assert_eq!(changes.len(), 1, "solo debe haber un prompt vigente");
    assert_eq!(changes[0]["entityType"], "prompt");
    assert_eq!(changes[0]["syncId"], prompt_sync.as_str());
    assert_eq!(changes[0]["serverRev"].as_i64(), Some(updated_server_rev));
    assert_eq!(changes[0]["payload"]["title"], "Actualizado");
    assert_eq!(changes[0]["payload"]["body"], "Cuerpo v2");
    assert_eq!(changes[0]["payload"]["currentVersionNumber"], 2);
    assert_eq!(pulled.json["hasMore"], false);
    let cursor = pulled.json["cursor"].as_str().expect("cursor").to_string();

    let empty = pull(&app, &session.access, &format!("cursor={cursor}")).await;
    assert_eq!(empty.status, StatusCode::OK);
    assert_eq!(empty.json["changes"].as_array().map(Vec::len), Some(0));
    assert_eq!(empty.json["hasMore"], false);
    assert_eq!(empty.json["cursor"], cursor.as_str());

    // Aislamiento: otra cuenta no ve los datos de la primera.
    let other = register_verify_login(&app, "otro@example.com", STRONG_PASSWORD).await;
    let other_pull = pull(&app, &other.access, "").await;
    assert_eq!(other_pull.status, StatusCode::OK);
    assert_eq!(other_pull.json["changes"].as_array().map(Vec::len), Some(0));
}

#[sqlx::test(migrations = "./migrations")]
async fn metadatos_obsoletos_no_regresan_el_cuerpo(pool: sqlx::PgPool) {
    let (app, session) = start(pool, "metadatos@example.com").await;
    let prompt_sync = ulid();

    let first = push(
        &app,
        &session.access,
        "device-a",
        vec![prompt_op(
            &op_id(),
            &prompt_sync,
            1,
            "Original",
            "Cuerpo v1",
            1,
        )],
    )
    .await;
    assert_eq!(first.status, StatusCode::OK);

    // Dispositivo A edita cuerpo → v2.
    let edit = push(
        &app,
        &session.access,
        "device-a",
        vec![prompt_op(
            &op_id(),
            &prompt_sync,
            2,
            "Título v2",
            "Cuerpo v2",
            2,
        )],
    )
    .await;
    assert_eq!(edit.status, StatusCode::OK);

    // Dispositivo B, con base vieja v1 y rev mayor (toggle de favorito),
    // no debe pisar título/cuerpo/versión, pero sí su metadato.
    let mut stale_meta = prompt_op(&op_id(), &prompt_sync, 3, "Original", "Cuerpo v1", 1);
    stale_meta["updatedAt"] = json!(later_iso(1000));
    stale_meta["payload"]["isFavorite"] = json!(true);
    let accepted = push(&app, &session.access, "device-b", vec![stale_meta]).await;
    assert_eq!(accepted.status, StatusCode::OK, "{}", accepted.raw);
    assert_eq!(accepted.json["conflicts"].as_array().map(Vec::len), Some(0));

    let pulled = pull(&app, &session.access, "").await;
    let payload = &pulled.json["changes"][0]["payload"];
    assert_eq!(payload["body"], "Cuerpo v2");
    assert_eq!(payload["title"], "Título v2");
    assert_eq!(payload["currentVersionNumber"], 2);
    assert_eq!(payload["isFavorite"], true);
}

#[sqlx::test(migrations = "./migrations")]
async fn conflicto_de_cuerpo_divergente_y_edicion_secuencial(pool: sqlx::PgPool) {
    let (app, session) = start(pool, "divergencia@example.com").await;
    let prompt_sync = ulid();

    let base = push(
        &app,
        &session.access,
        "device-a",
        vec![prompt_op(
            &op_id(),
            &prompt_sync,
            1,
            "Base",
            "Cuerpo base",
            1,
        )],
    )
    .await;
    assert_eq!(base.status, StatusCode::OK);

    // Device B edita el cuerpo manteniendo la misma versión → conflicto.
    let conflict_op = op_id();
    let mut divergent = prompt_op(
        &conflict_op,
        &prompt_sync,
        2,
        "Base",
        "Cuerpo B divergente",
        1,
    );
    divergent["updatedAt"] = json!(later_iso(1000));
    let conflicted = push(&app, &session.access, "device-b", vec![divergent.clone()]).await;
    assert_eq!(conflicted.status, StatusCode::OK, "{}", conflicted.raw);
    assert_eq!(
        conflicted.json["accepted"].as_array().map(Vec::len),
        Some(0)
    );
    let conflicts = conflicted.json["conflicts"].as_array().expect("conflicts");
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0]["syncId"], prompt_sync.as_str());
    assert_eq!(conflicts[0]["reason"], "body_diverged");
    assert_eq!(conflicts[0]["localRev"], 2);
    assert_eq!(conflicts[0]["remoteRev"], 1);

    // Reintentar la misma operación reporta el mismo conflicto (idempotencia).
    let replay = push(&app, &session.access, "device-b", vec![divergent]).await;
    assert_eq!(replay.status, StatusCode::OK);
    assert_eq!(replay.json["conflicts"][0]["reason"], "body_diverged");
    assert_eq!(replay.json["conflicts"][0]["remoteRev"], 1);

    // El servidor conserva el cuerpo remoto.
    let pulled = pull(&app, &session.access, "").await;
    assert_eq!(pulled.json["changes"][0]["payload"]["body"], "Cuerpo base");

    // Edición secuencial normal desde otro dispositivo (versión 2) sí se acepta.
    let sequential = push(
        &app,
        &session.access,
        "device-c",
        vec![prompt_op(
            &op_id(),
            &prompt_sync,
            2,
            "Base",
            "Cuerpo v2 secuencial",
            2,
        )],
    )
    .await;
    assert_eq!(sequential.status, StatusCode::OK);
    assert_eq!(
        sequential.json["conflicts"].as_array().map(Vec::len),
        Some(0)
    );
    assert_eq!(
        sequential.json["accepted"].as_array().map(Vec::len),
        Some(1)
    );

    let pulled = pull(&app, &session.access, "").await;
    assert_eq!(
        pulled.json["changes"][0]["payload"]["body"],
        "Cuerpo v2 secuencial"
    );
    assert_eq!(
        pulled.json["changes"][0]["payload"]["currentVersionNumber"],
        2
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn versiones_inmutables_y_duplicados(pool: sqlx::PgPool) {
    let (app, session) = start(pool, "versiones@example.com").await;
    let prompt_sync = ulid();
    let version_sync = ulid();

    let first_op = version_op(&op_id(), &version_sync, &prompt_sync, 1, "Contenido v1");
    let created = push(&app, &session.access, "device-a", vec![first_op.clone()]).await;
    assert_eq!(created.status, StatusCode::OK, "{}", created.raw);
    let server_rev = created.json["accepted"][0]["serverRev"]
        .as_i64()
        .expect("serverRev");

    // Mismo snapshot con otro op_id: aceptado sin cambios.
    let mut identical_op = first_op;
    identical_op["opId"] = json!(op_id());
    let identical = push(&app, &session.access, "device-b", vec![identical_op]).await;
    assert_eq!(identical.status, StatusCode::OK, "{}", identical.raw);
    assert_eq!(
        identical.json["accepted"][0]["serverRev"].as_i64(),
        Some(server_rev)
    );

    // Mismo sync_id con contenido distinto: la versión es inmutable.
    let mutated = push(
        &app,
        &session.access,
        "device-b",
        vec![version_op(
            &op_id(),
            &version_sync,
            &prompt_sync,
            1,
            "Contenido mutado",
        )],
    )
    .await;
    assert_eq!(mutated.status, StatusCode::OK);
    assert_eq!(
        mutated.json["conflicts"][0]["reason"],
        "versioned_duplicate"
    );

    // Otro sync_id reclamando el mismo (prompt, número) también es duplicado.
    let duplicate_number = push(
        &app,
        &session.access,
        "device-b",
        vec![version_op(
            &op_id(),
            &ulid(),
            &prompt_sync,
            1,
            "Otra versión con mismo número",
        )],
    )
    .await;
    assert_eq!(duplicate_number.status, StatusCode::OK);
    assert_eq!(
        duplicate_number.json["conflicts"][0]["reason"],
        "versioned_duplicate"
    );
    assert_eq!(
        duplicate_number.json["accepted"].as_array().map(Vec::len),
        Some(0)
    );

    // La unión conserva la primera versión en el pull.
    let pulled = pull(&app, &session.access, "").await;
    let changes = pulled.json["changes"].as_array().expect("changes");
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0]["payload"]["body"], "Contenido v1");
}

#[sqlx::test(migrations = "./migrations")]
async fn tombstone_vs_edicion_y_revive_de_prompt_tag(pool: sqlx::PgPool) {
    let (app, session) = start(pool, "tombstones@example.com").await;
    let prompt_sync = ulid();

    let base = push(
        &app,
        &session.access,
        "device-a",
        vec![prompt_op(&op_id(), &prompt_sync, 1, "Vivo", "Cuerpo", 1)],
    )
    .await;
    assert_eq!(base.status, StatusCode::OK);

    // Borrado más nuevo: aceptado.
    let delete_op = json!({
        "opId": op_id(),
        "entityType": "prompt",
        "syncId": prompt_sync,
        "rev": 2,
        "deletedAt": now_iso(),
        "updatedAt": now_iso(),
        "payload": {},
    });
    let deleted = push(&app, &session.access, "device-a", vec![delete_op]).await;
    assert_eq!(deleted.status, StatusCode::OK, "{}", deleted.raw);
    assert_eq!(deleted.json["accepted"].as_array().map(Vec::len), Some(1));

    let pulled = pull(&app, &session.access, "").await;
    assert!(pulled.json["changes"][0]["deletedAt"].is_string());

    // Edición concurrente con la misma rev que el tombstone → conflicto manual.
    let concurrent = json!({
        "opId": op_id(),
        "entityType": "prompt",
        "syncId": prompt_sync,
        "rev": 2,
        "deletedAt": null,
        "updatedAt": later_iso(1000),
        "payload": prompt_payload("Editado", "Cuerpo editado", 2),
    });
    let conflict = push(&app, &session.access, "device-b", vec![concurrent]).await;
    assert_eq!(conflict.status, StatusCode::OK);
    assert_eq!(conflict.json["conflicts"][0]["reason"], "tombstone_vs_edit");
    assert_eq!(conflict.json["conflicts"][0]["remoteRev"], 2);

    // Edición anterior (rev menor) al tombstone: el tombstone gana, no-op.
    let older_edit = json!({
        "opId": op_id(),
        "entityType": "prompt",
        "syncId": prompt_sync,
        "rev": 1,
        "deletedAt": null,
        "updatedAt": later_iso(2000),
        "payload": prompt_payload("Viejo", "Cuerpo viejo", 1),
    });
    let stale = push(&app, &session.access, "device-b", vec![older_edit]).await;
    assert_eq!(stale.status, StatusCode::OK);
    assert_eq!(stale.json["conflicts"].as_array().map(Vec::len), Some(0));
    assert_eq!(stale.json["accepted"].as_array().map(Vec::len), Some(1));

    // El prompt sigue tombstone.
    let pulled = pull(&app, &session.access, "").await;
    assert!(pulled.json["changes"][0]["deletedAt"].is_string());

    // PromptTag: crear, borrar, revivir con rev mayor.
    let tag_link = ulid();
    let tag_sync = ulid();
    let link_payload = |prompt: &str, tag: &str| json!({ "promptSyncId": prompt, "tagSyncId": tag, "assignedAt": now_iso() });
    let link_op = |id: &str, sync_id: &str, rev: i64, deleted: bool, payload: Value| {
        json!({
            "opId": id,
            "entityType": "prompt_tag",
            "syncId": sync_id,
            "rev": rev,
            "deletedAt": if deleted { Some(now_iso()) } else { None },
            "updatedAt": now_iso(),
            "payload": payload,
        })
    };

    let link_created = push(
        &app,
        &session.access,
        "device-a",
        vec![link_op(
            &op_id(),
            &tag_link,
            1,
            false,
            link_payload(&prompt_sync, &tag_sync),
        )],
    )
    .await;
    assert_eq!(link_created.status, StatusCode::OK);

    let empty_tombstone = link_op(&op_id(), &ulid(), 1, true, json!({}));
    let unknown_tombstone = push(&app, &session.access, "device-a", vec![empty_tombstone]).await;
    assert_eq!(unknown_tombstone.status, StatusCode::OK);
    assert_eq!(unknown_tombstone.json["accepted"][0]["serverRev"], 0);

    let link_deleted = push(
        &app,
        &session.access,
        "device-a",
        vec![link_op(&op_id(), &tag_link, 2, true, json!({}))],
    )
    .await;
    assert_eq!(link_deleted.status, StatusCode::OK);
    let pulled_after_delete = pull(&app, &session.access, "").await;
    let link_change = pulled_after_delete.json["changes"]
        .as_array()
        .expect("changes")
        .iter()
        .find(|change| change["syncId"] == tag_link.as_str())
        .cloned()
        .expect("cambio de prompt_tag");
    assert!(link_change["deletedAt"].is_string());

    let link_revived = push(
        &app,
        &session.access,
        "device-b",
        vec![link_op(
            &op_id(),
            &tag_link,
            3,
            false,
            link_payload(&prompt_sync, &tag_sync),
        )],
    )
    .await;
    assert_eq!(link_revived.status, StatusCode::OK, "{}", link_revived.raw);
    let pulled_after_revive = pull(&app, &session.access, "").await;
    let revived_change = pulled_after_revive.json["changes"]
        .as_array()
        .expect("changes")
        .iter()
        .find(|change| change["syncId"] == tag_link.as_str())
        .cloned()
        .expect("cambio de prompt_tag revivido");
    assert!(revived_change["deletedAt"].is_null());

    // Misma relación con otra identidad: duplicado versionado.
    let duplicate_link = push(
        &app,
        &session.access,
        "device-b",
        vec![link_op(
            &op_id(),
            &ulid(),
            1,
            false,
            link_payload(&prompt_sync, &tag_sync),
        )],
    )
    .await;
    assert_eq!(duplicate_link.status, StatusCode::OK);
    assert_eq!(
        duplicate_link.json["conflicts"][0]["reason"],
        "versioned_duplicate"
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn pull_pagina_y_ordena_la_union_de_entidades(pool: sqlx::PgPool) {
    let (app, session) = start(pool, "paginacion@example.com").await;
    let prompt_sync = ulid();
    let version_sync = ulid();
    let category_sync = ulid();
    let tag_sync = ulid();
    let link_sync = ulid();
    let ts = now_iso();

    let ops = vec![
        json!({
            "opId": op_id(),
            "entityType": "category",
            "syncId": category_sync,
            "rev": 1,
            "updatedAt": ts,
            "payload": {
                "name": "Categoría",
                "slug": "categoria",
                "parentSyncId": null,
                "path": "categoria",
                "sortOrder": 0,
                "createdAt": ts,
                "updatedAt": ts,
            },
        }),
        json!({
            "opId": op_id(),
            "entityType": "tag",
            "syncId": tag_sync,
            "rev": 1,
            "updatedAt": ts,
            "payload": {
                "name": "tag",
                "slug": "tag",
                "color": null,
                "status": "active",
                "createdAt": ts,
                "updatedAt": ts,
            },
        }),
        prompt_op(&op_id(), &prompt_sync, 1, "Paginado", "Cuerpo", 1),
        version_op(&op_id(), &version_sync, &prompt_sync, 1, "Cuerpo"),
        json!({
            "opId": op_id(),
            "entityType": "prompt_tag",
            "syncId": link_sync,
            "rev": 1,
            "updatedAt": ts,
            "payload": {
                "promptSyncId": prompt_sync,
                "tagSyncId": tag_sync,
                "assignedAt": ts,
            },
        }),
    ];

    let pushed = push(&app, &session.access, "device-a", ops).await;
    assert_eq!(pushed.status, StatusCode::OK, "{}", pushed.raw);
    assert_eq!(pushed.json["accepted"].as_array().map(Vec::len), Some(5));

    let mut all: Vec<(String, String)> = Vec::new();
    let mut cursor: Option<String> = None;
    let mut pages = 0;
    loop {
        pages += 1;
        assert!(pages <= 5, "demasiadas páginas");
        let query = match &cursor {
            Some(value) => format!("limit=2&cursor={value}"),
            None => "limit=2".to_string(),
        };
        let page = pull(&app, &session.access, &query).await;
        assert_eq!(page.status, StatusCode::OK, "{}", page.raw);
        let changes = page.json["changes"].as_array().expect("changes");
        assert!(changes.len() <= 2);
        for change in changes {
            all.push((
                change["serverRev"].to_string(),
                change["entityType"].as_str().expect("entity").to_string(),
            ));
        }
        let has_more = page.json["hasMore"].as_bool().expect("hasMore");
        cursor = page.json["cursor"].as_str().map(str::to_string);
        if !has_more {
            break;
        }
    }

    assert_eq!(pages, 3);
    assert_eq!(all.len(), 5);
    let mut revs: Vec<i64> = all
        .iter()
        .map(|(rev, _)| rev.parse::<i64>().expect("rev numérico"))
        .collect();
    let sorted = {
        let mut copy = revs.clone();
        copy.sort_unstable();
        copy
    };
    assert_eq!(revs, sorted);
    revs.dedup();
    assert_eq!(revs.len(), 5);
    let mut entity_types: Vec<String> = all.into_iter().map(|(_, entity)| entity).collect();
    entity_types.sort();
    assert_eq!(
        entity_types,
        vec![
            "category".to_string(),
            "prompt".to_string(),
            "prompt_tag".to_string(),
            "prompt_version".to_string(),
            "tag".to_string()
        ]
    );
}
