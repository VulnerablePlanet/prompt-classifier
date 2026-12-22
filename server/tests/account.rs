mod common;

use axum::http::{header, StatusCode};
use common::*;
use serde_json::{json, Value};

fn ulid() -> String {
    promptvault_server::ids::new_ulid()
}

fn cache_control(response: &TestResponse) -> Option<&str> {
    response
        .headers
        .get(header::CACHE_CONTROL)
        .and_then(|value| value.to_str().ok())
}

async fn second_login(app: &TestApp, email: &str) -> Session {
    let response = login(app, email, STRONG_PASSWORD).await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.raw);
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

fn prompt_op(op_id: &str, sync_id: &str) -> Value {
    let ts = now_iso();
    json!({
        "opId": op_id,
        "entityType": "prompt",
        "syncId": sync_id,
        "rev": 1,
        "deletedAt": null,
        "updatedAt": ts,
        "payload": {
            "title": "Prompt local exportable",
            "body": "Cuerpo local privado que solo debe aparecer en la exportación.",
            "categorySyncId": null,
            "tags": [],
            "isFavorite": false,
            "status": "active",
            "currentVersionNumber": 1,
            "createdAt": ts,
            "updatedAt": ts,
        },
    })
}

fn version_op(op_id: &str, sync_id: &str, prompt_sync_id: &str) -> Value {
    let ts = now_iso();
    json!({
        "opId": op_id,
        "entityType": "prompt_version",
        "syncId": sync_id,
        "rev": 1,
        "deletedAt": null,
        "updatedAt": ts,
        "payload": {
            "promptSyncId": prompt_sync_id,
            "versionNumber": 1,
            "title": "Prompt local exportable",
            "body": "Cuerpo local privado que solo debe aparecer en la exportación.",
            "bodySize": 64,
            "tokenEstimate": 12,
            "changeKind": "create",
            "editorNote": null,
            "createdAt": ts,
        },
    })
}

async fn push_prompt(app: &TestApp, token: &str) -> String {
    let prompt_sync = ulid();
    let response = app
        .request(
            "POST",
            "/v1/sync/push",
            Some(token),
            Some(json!({
                "deviceId": "device-export",
                "operations": [
                    prompt_op(&ulid(), &prompt_sync),
                    version_op(&ulid(), &ulid(), &prompt_sync),
                ],
            })),
        )
        .await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.raw);
    prompt_sync
}

async fn publish_prompt(app: &TestApp, token: &str, title: &str, body: &str) -> String {
    let response = app
        .request(
            "POST",
            "/v1/community/prompts",
            Some(token),
            Some(json!({
                "localSyncId": ulid(),
                "versionNumber": 1,
                "title": title,
                "body": body,
                "tags": ["exportacion"],
                "category": "Pruebas",
                "license": "CC0-1.0",
            })),
        )
        .await;
    assert_eq!(response.status, StatusCode::CREATED, "{}", response.raw);
    response.json["id"].as_str().expect("id").to_string()
}

#[sqlx::test(migrations = "./migrations")]
async fn perfil_sesiones_y_cierre_de_todas_las_sesiones(pool: sqlx::PgPool) {
    let app = TestApp::new(pool).await;
    let first = register_verify_login(&app, "sesiones@example.com", STRONG_PASSWORD).await;
    let second = second_login(&app, "sesiones@example.com").await;
    assert_eq!(first.user_id, second.user_id);
    assert_ne!(first.refresh, second.refresh);

    // Perfil: 200, sin caché y sin secretos.
    let me = app
        .request("GET", "/v1/me", Some(&first.access), None)
        .await;
    assert_eq!(me.status, StatusCode::OK, "{}", me.raw);
    assert_eq!(cache_control(&me), Some("no-store"));
    assert_eq!(me.json["id"], first.user_id.as_str());
    assert_eq!(me.json["email"], "sesiones@example.com");
    assert_eq!(me.json["emailVerified"], true);
    assert!(me.json["createdAt"].is_string());
    assert!(!me.raw.contains("password"));
    assert!(!me.raw.contains(&first.access));
    assert!(!me.raw.contains(&first.refresh));

    let me_unauth = app.request("GET", "/v1/me", None, None).await;
    assert_eq!(me_unauth.status, StatusCode::UNAUTHORIZED);

    // Dos sesiones activas, exactamente una marcada como actual.
    let sessions = app
        .request("GET", "/v1/me/sessions", Some(&first.access), None)
        .await;
    assert_eq!(sessions.status, StatusCode::OK, "{}", sessions.raw);
    assert_eq!(cache_control(&sessions), Some("no-store"));
    let list = sessions.json.as_array().expect("sesiones");
    assert_eq!(list.len(), 2);
    assert_eq!(
        list.iter()
            .filter(|session| session["current"] == json!(true))
            .count(),
        1
    );
    for session in list {
        assert_eq!(session["id"].as_str().map(str::len), Some(26));
        assert!(session["createdAt"].is_string());
        assert!(session["lastUsedAt"].is_string());
        assert!(session.get("userAgent").is_some());
        assert!(session.get("token").is_none());
        assert!(session.get("refreshToken").is_none());
    }
    assert!(!sessions.raw.contains(&first.access));
    assert!(!sessions.raw.contains(&first.refresh));

    let sessions_unauth = app.request("GET", "/v1/me/sessions", None, None).await;
    assert_eq!(sessions_unauth.status, StatusCode::UNAUTHORIZED);

    // Cerrar todas las sesiones: invalida access y refresh tokens de ambas.
    let revoked = app
        .request("DELETE", "/v1/me/sessions", Some(&first.access), None)
        .await;
    assert_eq!(revoked.status, StatusCode::NO_CONTENT);
    assert_eq!(cache_control(&revoked), Some("no-store"));

    for session in [&first, &second] {
        let me_after = app
            .request("GET", "/v1/me", Some(&session.access), None)
            .await;
        assert_eq!(me_after.status, StatusCode::UNAUTHORIZED);
        let refresh_after = app
            .request(
                "POST",
                "/v1/auth/refresh",
                None,
                Some(json!({ "refreshToken": session.refresh })),
            )
            .await;
        assert_eq!(refresh_after.status, StatusCode::UNAUTHORIZED);
        assert_eq!(refresh_after.json["error"]["code"], "auth.invalid_refresh");
    }

    let revoked_audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE event_type = 'auth.sessions_revoked'",
    )
    .fetch_one(&app.pool)
    .await
    .expect("auditoría de revocación");
    assert_eq!(revoked_audits, 1);

    let list_after = app
        .request("GET", "/v1/me/sessions", Some(&first.access), None)
        .await;
    assert_eq!(list_after.status, StatusCode::UNAUTHORIZED);

    // Un nuevo login vuelve a funcionar y logout revoca esa sesión.
    let third = second_login(&app, "sesiones@example.com").await;
    let logout = app
        .request(
            "POST",
            "/v1/auth/logout",
            Some(&third.access),
            Some(json!({ "refreshToken": third.refresh })),
        )
        .await;
    assert_eq!(logout.status, StatusCode::NO_CONTENT, "{}", logout.raw);
    assert_eq!(cache_control(&logout), Some("no-store"));

    let me_logged_out = app
        .request("GET", "/v1/me", Some(&third.access), None)
        .await;
    assert_eq!(me_logged_out.status, StatusCode::UNAUTHORIZED);
    let refresh_logged_out = app
        .request(
            "POST",
            "/v1/auth/refresh",
            None,
            Some(json!({ "refreshToken": third.refresh })),
        )
        .await;
    assert_eq!(refresh_logged_out.status, StatusCode::UNAUTHORIZED);

    let delete_unauth = app.request("DELETE", "/v1/me/sessions", None, None).await;
    assert_eq!(delete_unauth.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "./migrations")]
async fn exportacion_incluye_datos_y_no_expone_secretos(pool: sqlx::PgPool) {
    let app = TestApp::new(pool).await;
    let owner = register_verify_login(&app, "exporta@example.com", STRONG_PASSWORD).await;
    let other = register_verify_login(&app, "otra-cuenta@example.com", STRONG_PASSWORD).await;

    let prompt_sync = push_prompt(&app, &owner.access).await;
    let published_id = publish_prompt(
        &app,
        &owner.access,
        "Prompt propio exportable",
        "Cuerpo público propio para la exportación.",
    )
    .await;
    let other_prompt_id = publish_prompt(
        &app,
        &other.access,
        "Prompt ajeno",
        "Cuerpo público de otra persona.",
    )
    .await;

    let reported = app
        .request(
            "POST",
            "/v1/reports",
            Some(&owner.access),
            Some(json!({
                "communityPromptId": other_prompt_id,
                "reason": "spam",
                "detail": "Detalle del reporte propio.",
            })),
        )
        .await;
    assert_eq!(reported.status, StatusCode::CREATED, "{}", reported.raw);
    let report_id = reported.json["id"].as_str().expect("report id").to_string();

    let unauth = app.request("POST", "/v1/me/export", None, None).await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);

    let exported = app
        .request("POST", "/v1/me/export", Some(&owner.access), None)
        .await;
    assert_eq!(exported.status, StatusCode::OK, "{}", exported.raw);
    assert_eq!(cache_control(&exported), Some("no-store"));
    assert!(exported.json["exportedAt"].is_string());

    // Perfil y datos de sincronización.
    assert_eq!(exported.json["user"]["id"], owner.user_id.as_str());
    assert_eq!(exported.json["user"]["email"], "exporta@example.com");
    let prompts = exported.json["sync"]["prompts"]
        .as_array()
        .expect("sync.prompts");
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0]["syncId"], prompt_sync.as_str());
    assert_eq!(prompts[0]["payload"]["title"], "Prompt local exportable");
    assert_eq!(prompts[0]["rev"], 1);
    assert!(prompts[0]["serverRev"].as_i64().is_some());
    assert!(prompts[0]["deletedAt"].is_null());
    assert_eq!(prompts[0]["lastDeviceId"], "device-export");
    assert_eq!(
        exported.json["sync"]["promptVersions"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );
    for key in ["categories", "tags", "promptTags"] {
        assert!(
            exported.json["sync"][key].is_array(),
            "sync.{key} debe ser un arreglo"
        );
    }

    // Contenido comunitario propio y reportes emitidos.
    let community = exported.json["community"]["prompts"]
        .as_array()
        .expect("community.prompts");
    assert_eq!(community.len(), 1);
    assert_eq!(community[0]["id"], published_id.as_str());
    assert_eq!(community[0]["tags"], json!(["exportacion"]));
    assert_eq!(community[0]["status"], "published");
    assert_eq!(community[0]["sourceVersionNumber"], 1);
    assert!(community[0].get("authorId").is_none());

    let reports = exported.json["community"]["reports"]
        .as_array()
        .expect("community.reports");
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0]["id"], report_id.as_str());
    assert_eq!(reports[0]["communityPromptId"], other_prompt_id.as_str());
    assert_eq!(reports[0]["reason"], "spam");
    assert_eq!(reports[0]["detail"], "Detalle del reporte propio.");
    assert_eq!(reports[0]["severity"], "low");
    assert_eq!(reports[0]["status"], "open");

    // La exportación no filtra secretos propios ni datos de otras cuentas.
    for secret in [
        STRONG_PASSWORD,
        owner.access.as_str(),
        owner.refresh.as_str(),
        "password_hash",
        "token_hash",
        "otra-cuenta@example.com",
    ] {
        assert!(
            !exported.raw.contains(secret),
            "la exportación no debe contener {secret}"
        );
    }
}

#[sqlx::test(migrations = "./migrations")]
async fn borrado_de_cuenta_anonimiza_y_no_afecta_a_otras(pool: sqlx::PgPool) {
    let app = TestApp::new(pool).await;
    let author = register_verify_login(&app, "baja@example.com", STRONG_PASSWORD).await;
    let other = register_verify_login(&app, "vecina@example.com", STRONG_PASSWORD).await;
    let reporter = register_verify_login(&app, "denunciante@example.com", STRONG_PASSWORD).await;

    let prompt_sync = push_prompt(&app, &author.access).await;
    let author_prompt = publish_prompt(
        &app,
        &author.access,
        "Prompt de autora que se da de baja",
        "Cuerpo que debe conservarse anonimizado tras la baja.",
    )
    .await;
    let other_prompt = publish_prompt(
        &app,
        &other.access,
        "Prompt de otra cuenta",
        "Cuerpo de otra cuenta que no debe tocarse.",
    )
    .await;

    // La autora reporta el prompt ajeno y copia el prompt ajeno.
    let author_report = app
        .request(
            "POST",
            "/v1/reports",
            Some(&author.access),
            Some(json!({
                "communityPromptId": other_prompt,
                "reason": "spam",
            })),
        )
        .await;
    assert_eq!(
        author_report.status,
        StatusCode::CREATED,
        "{}",
        author_report.raw
    );
    let author_report_id = author_report.json["id"].as_str().expect("id").to_string();

    let copied = app
        .request(
            "POST",
            &format!("/v1/community/prompts/{other_prompt}/copy"),
            Some(&author.access),
            Some(json!({ "clientEventId": "evt-autora" })),
        )
        .await;
    assert_eq!(copied.status, StatusCode::NO_CONTENT);

    // Otra persona reporta el prompt de la autora (no debe tocarse su autoría).
    let reporter_report = app
        .request(
            "POST",
            "/v1/reports",
            Some(&reporter.access),
            Some(json!({
                "communityPromptId": author_prompt,
                "reason": "spam",
            })),
        )
        .await;
    assert_eq!(reporter_report.status, StatusCode::CREATED);

    // Baja de cuenta.
    let deleted = app
        .request("DELETE", "/v1/me", Some(&author.access), None)
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.raw);
    assert_eq!(cache_control(&deleted), Some("no-store"));

    // La sesión y credenciales de la cuenta eliminada quedan invalidadas.
    let me_after = app
        .request("GET", "/v1/me", Some(&author.access), None)
        .await;
    assert_eq!(me_after.status, StatusCode::UNAUTHORIZED);
    let refresh_after = app
        .request(
            "POST",
            "/v1/auth/refresh",
            None,
            Some(json!({ "refreshToken": author.refresh })),
        )
        .await;
    assert_eq!(refresh_after.status, StatusCode::UNAUTHORIZED);
    assert_eq!(refresh_after.json["error"]["code"], "auth.invalid_refresh");
    let login_after = login(&app, "baja@example.com", STRONG_PASSWORD).await;
    assert_eq!(login_after.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        login_after.json["error"]["code"],
        "auth.invalid_credentials"
    );

    // Datos personales y de sincronización eliminados en cascada.
    let user_rows: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE id = $1")
        .bind(&author.user_id)
        .fetch_one(&app.pool)
        .await
        .expect("contar usuario");
    assert_eq!(user_rows, 0);
    let prompt_rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM prompts WHERE user_id = $1 AND sync_id = $2")
            .bind(&author.user_id)
            .bind(&prompt_sync)
            .fetch_one(&app.pool)
            .await
            .expect("contar prompt sincronizado");
    assert_eq!(prompt_rows, 0);
    for table in [
        "auth_sessions",
        "email_verification_tokens",
        "password_reset_tokens",
        "prompts",
        "prompt_versions",
        "categories",
        "tags",
        "prompt_tags",
    ] {
        let sql = format!("SELECT count(*) FROM {table} WHERE user_id = $1");
        let rows: i64 = sqlx::query_scalar(&sql)
            .bind(&author.user_id)
            .fetch_one(&app.pool)
            .await
            .expect("contar filas de la cuenta");
        assert_eq!(
            rows, 0,
            "{table} debe quedar vacío para la cuenta eliminada"
        );
    }
    let refresh_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM refresh_tokens rt
         JOIN auth_sessions s ON s.id = rt.session_id
         WHERE s.user_id = $1",
    )
    .bind(&author.user_id)
    .fetch_one(&app.pool)
    .await
    .expect("contar refresh tokens");
    assert_eq!(refresh_rows, 0);
    let copy_events: i64 =
        sqlx::query_scalar("SELECT count(*) FROM community_copy_events WHERE user_id = $1")
            .bind(&author.user_id)
            .fetch_one(&app.pool)
            .await
            .expect("contar copias");
    assert_eq!(copy_events, 0);

    // Contenido público de la autora: conservado, anonimizado y visible.
    let (author_id, author_name, status, body): (Option<String>, String, String, String) =
        sqlx::query_as(
            "SELECT author_id, author_name, status, body FROM community_prompts WHERE id = $1",
        )
        .bind(&author_prompt)
        .fetch_one(&app.pool)
        .await
        .expect("prompt anonimizado");
    assert!(author_id.is_none());
    assert_eq!(author_name, "Cuenta eliminada");
    assert_eq!(status, "published");
    assert_eq!(
        body,
        "Cuerpo que debe conservarse anonimizado tras la baja."
    );

    let public_detail = app
        .request(
            "GET",
            &format!("/v1/community/prompts/{author_prompt}"),
            None,
            None,
        )
        .await;
    assert_eq!(
        public_detail.status,
        StatusCode::OK,
        "{}",
        public_detail.raw
    );
    assert_eq!(public_detail.json["authorName"], "Cuenta eliminada");
    assert_eq!(public_detail.json["status"], "published");

    // El reporte emitido por la autora se conserva sin vínculo personal.
    let (reporter_user_id, report_target, report_reason): (Option<String>, String, String) =
        sqlx::query_as(
            "SELECT reporter_user_id, community_prompt_id, reason FROM reports WHERE id = $1",
        )
        .bind(&author_report_id)
        .fetch_one(&app.pool)
        .await
        .expect("reporte conservado");
    assert!(reporter_user_id.is_none());
    assert_eq!(report_target, other_prompt);
    assert_eq!(report_reason, "spam");

    // Auditoría de baja sin PII y sin contenido.
    let (actor, role, metadata): (Option<String>, String, Value) = sqlx::query_as(
        "SELECT actor_user_id, actor_role, metadata FROM audit_events
         WHERE event_type = 'account.deleted' AND target_id = $1",
    )
    .bind(&author.user_id)
    .fetch_one(&app.pool)
    .await
    .expect("auditoría de baja");
    assert!(actor.is_none());
    assert_eq!(role, "user");
    assert_eq!(metadata["anonymizedPrompts"], 1);
    let metadata_text = metadata.to_string();
    assert!(!metadata_text.contains("baja@example.com"));
    assert!(!metadata_text.contains("Cuerpo que debe conservarse"));

    // El email queda libre de nuevo: se puede volver a registrar.
    let re_registered = register(&app, "baja@example.com", STRONG_PASSWORD).await;
    assert_eq!(re_registered.status, StatusCode::ACCEPTED);

    // Las otras cuentas no se ven afectadas.
    let other_me = app
        .request("GET", "/v1/me", Some(&other.access), None)
        .await;
    assert_eq!(other_me.status, StatusCode::OK);
    assert_eq!(other_me.json["email"], "vecina@example.com");
    let other_public = app
        .request(
            "GET",
            &format!("/v1/community/prompts/{other_prompt}"),
            None,
            None,
        )
        .await;
    assert_eq!(other_public.status, StatusCode::OK);
    let other_author: String =
        sqlx::query_scalar("SELECT author_name FROM community_prompts WHERE id = $1")
            .bind(&other_prompt)
            .fetch_one(&app.pool)
            .await
            .expect("autoría ajena");
    assert!(other_author.starts_with("Usuario "));
    assert_ne!(other_author, "Cuenta eliminada");

    let reporter_still_set: Option<String> = sqlx::query_scalar(
        "SELECT reporter_user_id FROM reports WHERE community_prompt_id = $1 AND reason = 'spam'
         AND reporter_user_id = $2",
    )
    .bind(&author_prompt)
    .bind(&reporter.user_id)
    .fetch_optional(&app.pool)
    .await
    .expect("reporte de tercero");
    assert_eq!(
        reporter_still_set.as_deref(),
        Some(reporter.user_id.as_str())
    );
}
