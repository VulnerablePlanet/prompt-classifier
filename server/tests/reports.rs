mod common;

use axum::http::{header, StatusCode};
use common::*;
use promptvault_server::Config;
use serde_json::{json, Value};

fn ulid() -> String {
    promptvault_server::ids::new_ulid()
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
                "tags": [],
                "category": null,
                "license": "CC0-1.0",
            })),
        )
        .await;
    assert_eq!(response.status, StatusCode::CREATED, "{}", response.raw);
    response.json["id"].as_str().expect("id").to_string()
}

async fn report(
    app: &TestApp,
    token: &str,
    prompt_id: &str,
    reason: &str,
    detail: Option<&str>,
) -> TestResponse {
    app.request(
        "POST",
        "/v1/reports",
        Some(token),
        Some(json!({
            "communityPromptId": prompt_id,
            "reason": reason,
            "detail": detail,
        })),
    )
    .await
}

async fn count_rows(app: &TestApp, table: &str) -> i64 {
    let sql = format!("SELECT count(*) FROM {table}");
    sqlx::query_scalar(&sql)
        .fetch_one(&app.pool)
        .await
        .expect("contar filas")
}

#[sqlx::test(migrations = "./migrations")]
async fn reportes_validan_acceso_motivo_detalle_y_objetivo(pool: sqlx::PgPool) {
    let app = TestApp::new(pool).await;
    let author = register_verify_login(&app, "autora@example.com", STRONG_PASSWORD).await;
    let reporter = register_verify_login(&app, "reporta@example.com", STRONG_PASSWORD).await;
    let prompt_id = publish_prompt(
        &app,
        &author.access,
        "Prompt reportable",
        "Cuerpo del prompt reportable con contenido sensible.",
    )
    .await;

    let unauth = app
        .request(
            "POST",
            "/v1/reports",
            None,
            Some(json!({ "communityPromptId": prompt_id, "reason": "spam" })),
        )
        .await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);

    let invalid_target = report(&app, &reporter.access, "no-ulid", "spam", None).await;
    assert_eq!(invalid_target.status, StatusCode::NOT_FOUND);
    assert_eq!(
        invalid_target.json["error"]["code"],
        "reports.target_not_found"
    );

    let missing_target = report(&app, &reporter.access, &ulid(), "spam", None).await;
    assert_eq!(missing_target.status, StatusCode::NOT_FOUND);
    assert_eq!(
        missing_target.json["error"]["code"],
        "reports.target_not_found"
    );

    let bad_reason = report(&app, &reporter.access, &prompt_id, "inventado", None).await;
    assert_eq!(bad_reason.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_reason.json["error"]["field"], "reason");

    let long_detail = "x".repeat(1001);
    let too_long = report(
        &app,
        &reporter.access,
        &prompt_id,
        "spam",
        Some(&long_detail),
    )
    .await;
    assert_eq!(too_long.status, StatusCode::BAD_REQUEST);
    assert_eq!(too_long.json["error"]["field"], "detail");

    // Un usuario autenticado sin email verificado no puede reportar.
    sqlx::query("UPDATE users SET email_verified_at = NULL WHERE id = $1")
        .bind(&reporter.user_id)
        .execute(&app.pool)
        .await
        .expect("quitar verificación");
    let unverified = report(&app, &reporter.access, &prompt_id, "spam", None).await;
    assert_eq!(unverified.status, StatusCode::FORBIDDEN);
    assert_eq!(unverified.json["error"]["code"], "auth.email_not_verified");
    sqlx::query("UPDATE users SET email_verified_at = now() WHERE id = $1")
        .bind(&reporter.user_id)
        .execute(&app.pool)
        .await
        .expect("restaurar verificación");

    // Reporte válido: 201, cuerpo mínimo, sin caché y auditado.
    let created = report(
        &app,
        &reporter.access,
        &prompt_id,
        "spam",
        Some("  Publicidad encubierta repetida  "),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.raw);
    assert_eq!(
        created
            .headers
            .get(header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    let report_id = created.json["id"].as_str().expect("id");
    assert_eq!(report_id.len(), 26);
    assert_eq!(created.json["status"], "open");
    assert!(created.json.get("reporterUserId").is_none());

    let (reason, severity, detail, status): (String, String, Option<String>, String) =
        sqlx::query_as("SELECT reason, severity, detail, status FROM reports WHERE id = $1")
            .bind(report_id)
            .fetch_one(&app.pool)
            .await
            .expect("reporte persistido");
    assert_eq!(reason, "spam");
    assert_eq!(severity, "low");
    assert_eq!(detail.as_deref(), Some("Publicidad encubierta repetida"));
    assert_eq!(status, "open");

    // El prompt sigue publicado (gravedad baja y 1 reporte < umbral 3).
    let detail_response = app
        .request(
            "GET",
            &format!("/v1/community/prompts/{prompt_id}"),
            None,
            None,
        )
        .await;
    assert_eq!(detail_response.status, StatusCode::OK);

    // Auditoría sin datos sensibles.
    let metadata: Value = sqlx::query_scalar(
        "SELECT metadata FROM audit_events
         WHERE event_type = 'reports.created' AND target_id = $1",
    )
    .bind(report_id)
    .fetch_one(&app.pool)
    .await
    .expect("auditoría de reporte");
    let metadata_text = metadata.to_string();
    assert!(metadata_text.contains("spam"));
    assert!(!metadata_text.contains("Cuerpo del prompt"));
    assert!(!metadata_text.contains("reporta@example.com"));
}

#[sqlx::test(migrations = "./migrations")]
async fn reporte_duplicado_es_idempotente_y_umbral_oculta(pool: sqlx::PgPool) {
    let config = Config {
        auto_hide_report_threshold: 2,
        ..Config::default()
    };
    let app = TestApp::with_config(pool, config).await;
    let author = register_verify_login(&app, "autora@example.com", STRONG_PASSWORD).await;
    let reporter1 = register_verify_login(&app, "uno@example.com", STRONG_PASSWORD).await;
    let reporter2 = register_verify_login(&app, "dos@example.com", STRONG_PASSWORD).await;
    let reporter3 = register_verify_login(&app, "tres@example.com", STRONG_PASSWORD).await;

    let prompt_id = publish_prompt(
        &app,
        &author.access,
        "Prompt con umbral",
        "Cuerpo del prompt que alcanzará el umbral de reportes abiertos.",
    )
    .await;

    // Primer reporte del usuario 1: spam, gravedad baja.
    let first = report(&app, &reporter1.access, &prompt_id, "spam", None).await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.raw);
    let first_id = first.json["id"].as_str().expect("id").to_string();
    assert_eq!(first.json["status"], "open");

    // Mismo usuario, otro motivo: devuelve el reporte existente sin duplicar.
    let duplicate = report(
        &app,
        &reporter1.access,
        &prompt_id,
        "abusive",
        Some("otra descripción"),
    )
    .await;
    assert_eq!(duplicate.status, StatusCode::CREATED);
    assert_eq!(duplicate.json["id"], first_id.as_str());
    assert_eq!(duplicate.json["status"], "open");
    assert_eq!(count_rows(&app, "reports").await, 1);
    let stored_reason: String = sqlx::query_scalar("SELECT reason FROM reports WHERE id = $1")
        .bind(&first_id)
        .fetch_one(&app.pool)
        .await
        .expect("motivo original");
    assert_eq!(stored_reason, "spam");
    assert_eq!(count_rows(&app, "moderation_actions").await, 0);

    // Sigue visible con 1 reporte abierto (umbral = 2).
    let visible = app
        .request(
            "GET",
            &format!("/v1/community/prompts/{prompt_id}"),
            None,
            None,
        )
        .await;
    assert_eq!(visible.status, StatusCode::OK);

    // Segundo reportero distinto alcanza el umbral: ocultación automática.
    let second = report(&app, &reporter2.access, &prompt_id, "other", None).await;
    assert_eq!(second.status, StatusCode::CREATED, "{}", second.raw);
    assert_eq!(count_rows(&app, "reports").await, 2);
    assert_eq!(count_rows(&app, "moderation_actions").await, 1);

    let (action, role, reason, actor): (String, String, Option<String>, Option<String>) =
        sqlx::query_as(
            "SELECT action, actor_role, reason, actor_user_id
             FROM moderation_actions WHERE community_prompt_id = $1",
        )
        .bind(&prompt_id)
        .fetch_one(&app.pool)
        .await
        .expect("acción de moderación");
    assert_eq!(action, "hide");
    assert_eq!(role, "system");
    assert_eq!(reason.as_deref(), Some("auto_hide:report_threshold"));
    assert!(actor.is_none());

    let hidden_audit: Value = sqlx::query_scalar(
        "SELECT metadata FROM audit_events
         WHERE event_type = 'moderation.hidden' AND target_id = $1",
    )
    .bind(&prompt_id)
    .fetch_one(&app.pool)
    .await
    .expect("auditoría de ocultación");
    assert_eq!(hidden_audit["reason"], "auto_hide:report_threshold");
    assert_eq!(hidden_audit["openReports"], 2);
    assert!(!hidden_audit.to_string().contains("Cuerpo del prompt"));

    let status: String = sqlx::query_scalar("SELECT status FROM community_prompts WHERE id = $1")
        .bind(&prompt_id)
        .fetch_one(&app.pool)
        .await
        .expect("estado del prompt");
    assert_eq!(status, "hidden");

    // Desaparece del catálogo público y del detalle.
    let public_detail = app
        .request(
            "GET",
            &format!("/v1/community/prompts/{prompt_id}"),
            None,
            None,
        )
        .await;
    assert_eq!(public_detail.status, StatusCode::NOT_FOUND);
    let public_list = app
        .request("GET", "/v1/community/prompts", None, None)
        .await;
    assert_eq!(public_list.status, StatusCode::OK);
    assert_eq!(public_list.json["items"].as_array().map(Vec::len), Some(0));

    // Se puede seguir reportando un prompt oculto, pero no se registra otra
    // ocultación duplicada.
    let third = report(&app, &reporter3.access, &prompt_id, "spam", None).await;
    assert_eq!(third.status, StatusCode::CREATED, "{}", third.raw);
    assert_ne!(third.json["id"], second.json["id"]);
    assert_eq!(count_rows(&app, "reports").await, 3);
    assert_eq!(count_rows(&app, "moderation_actions").await, 1);
}

#[sqlx::test(migrations = "./migrations")]
async fn gravedad_alta_oculta_de_inmediato_y_mapa_de_gravedad(pool: sqlx::PgPool) {
    let app = TestApp::new(pool).await;
    let author = register_verify_login(&app, "autora@example.com", STRONG_PASSWORD).await;
    let reporter1 = register_verify_login(&app, "uno@example.com", STRONG_PASSWORD).await;
    let reporter2 = register_verify_login(&app, "dos@example.com", STRONG_PASSWORD).await;
    let reporter3 = register_verify_login(&app, "tres@example.com", STRONG_PASSWORD).await;

    let p_copyright = publish_prompt(&app, &author.access, "Uno", "Cuerpo uno copyright.").await;
    let p_malware = publish_prompt(&app, &author.access, "Dos", "Cuerpo dos malware.").await;
    let p_personal = publish_prompt(&app, &author.access, "Tres", "Cuerpo tres datos.").await;
    let p_medium = publish_prompt(&app, &author.access, "Cuatro", "Cuerpo cuatro abuso.").await;

    // copyright → high → ocultación inmediata aunque sea el primer reporte.
    let copyright = report(&app, &reporter1.access, &p_copyright, "copyright", None).await;
    assert_eq!(copyright.status, StatusCode::CREATED);
    let copyright_id = copyright.json["id"].as_str().expect("id").to_string();

    // malware → high.
    let malware = report(&app, &reporter2.access, &p_malware, "malware", None).await;
    assert_eq!(malware.status, StatusCode::CREATED);
    let malware_id = malware.json["id"].as_str().expect("id").to_string();

    // personal_data → high.
    let personal = report(&app, &reporter1.access, &p_personal, "personal_data", None).await;
    assert_eq!(personal.status, StatusCode::CREATED);
    let personal_id = personal.json["id"].as_str().expect("id").to_string();

    // abusive → medium: no oculta por sí solo (umbral por defecto 3).
    let abusive = report(&app, &reporter2.access, &p_medium, "abusive", Some("   ")).await;
    assert_eq!(abusive.status, StatusCode::CREATED);
    let abusive_id = abusive.json["id"].as_str().expect("id").to_string();

    // other → low: tampoco oculta.
    let other = report(&app, &reporter3.access, &p_medium, "other", None).await;
    assert_eq!(other.status, StatusCode::CREATED);
    let other_id = other.json["id"].as_str().expect("id").to_string();

    for (report_id, expected) in [
        (&copyright_id, "high"),
        (&malware_id, "high"),
        (&personal_id, "high"),
        (&abusive_id, "medium"),
        (&other_id, "low"),
    ] {
        let severity: String = sqlx::query_scalar("SELECT severity FROM reports WHERE id = $1")
            .bind(report_id)
            .fetch_one(&app.pool)
            .await
            .expect("gravedad");
        assert_eq!(severity, expected, "gravedad de {report_id}");
    }

    // Detalle en blanco se normaliza a NULL.
    let blank_detail: Option<String> =
        sqlx::query_scalar("SELECT detail FROM reports WHERE id = $1")
            .bind(&abusive_id)
            .fetch_one(&app.pool)
            .await
            .expect("detalle");
    assert!(blank_detail.is_none());

    // Estados resultantes.
    for (prompt_id, expected) in [
        (&p_copyright, "hidden"),
        (&p_malware, "hidden"),
        (&p_personal, "hidden"),
        (&p_medium, "published"),
    ] {
        let status: String =
            sqlx::query_scalar("SELECT status FROM community_prompts WHERE id = $1")
                .bind(prompt_id)
                .fetch_one(&app.pool)
                .await
                .expect("estado");
        assert_eq!(status, expected, "estado de {prompt_id}");
    }

    // Cada ocultación de alta gravedad registra acción y auditoría propias.
    let reasons: Vec<(String, String)> =
        sqlx::query_as("SELECT actor_role, reason FROM moderation_actions ORDER BY created_at ASC")
            .fetch_all(&app.pool)
            .await
            .expect("acciones de moderación");
    assert_eq!(reasons.len(), 3);
    assert!(reasons
        .iter()
        .all(|(role, reason)| role == "system" && reason == "auto_hide:high_severity"));

    let hidden_audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE event_type = 'moderation.hidden'",
    )
    .fetch_one(&app.pool)
    .await
    .expect("auditorías de ocultación");
    assert_eq!(hidden_audits, 3);

    // El prompt de gravedad media sigue visible y luego se puede consultar.
    let visible = app
        .request(
            "GET",
            &format!("/v1/community/prompts/{p_medium}"),
            None,
            None,
        )
        .await;
    assert_eq!(visible.status, StatusCode::OK);

    // El reporte no filtra el cuerpo del prompt en la respuesta.
    assert!(!malware.raw.contains("Cuerpo dos malware"));
}
