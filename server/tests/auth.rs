mod common;

use axum::http::{header, StatusCode};
use common::*;
use promptvault_server::Config;
use serde_json::json;

#[sqlx::test(migrations = "./migrations")]
async fn register_es_uniforme_y_login_exige_email_verificado(pool: sqlx::PgPool) {
    let app = TestApp::new(pool).await;

    let first = register(&app, "Usuario@Example.COM", STRONG_PASSWORD).await;
    assert_eq!(first.status, StatusCode::ACCEPTED);
    assert_eq!(first.raw, "");
    assert_eq!(
        first
            .headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
    assert_eq!(
        app.email.count_for("verification", "usuario@example.com"),
        1
    );

    // Registro duplicado: misma respuesta uniforme y sin correo adicional.
    let duplicate = register(&app, "usuario@example.com", STRONG_PASSWORD).await;
    assert_eq!(duplicate.status, StatusCode::ACCEPTED);
    assert_eq!(duplicate.raw, "");
    assert_eq!(
        app.email.count_for("verification", "usuario@example.com"),
        1
    );

    // Login antes de verificar: credenciales correctas pero email pendiente.
    let pending = login(&app, "usuario@example.com", STRONG_PASSWORD).await;
    assert_eq!(pending.status, StatusCode::FORBIDDEN);
    assert_eq!(pending.json["error"]["code"], "auth.email_not_verified");

    // El token se captura del correo, nunca del log ni de la respuesta HTTP.
    let token = app
        .email
        .last_token("verification", "usuario@example.com")
        .expect("token");
    let verified = app
        .request(
            "POST",
            "/v1/auth/verify-email",
            None,
            Some(json!({ "token": token })),
        )
        .await;
    assert_eq!(verified.status, StatusCode::NO_CONTENT);
    let reused = app
        .request(
            "POST",
            "/v1/auth/verify-email",
            None,
            Some(json!({ "token": token })),
        )
        .await;
    assert_eq!(reused.status, StatusCode::BAD_REQUEST);
    assert_eq!(reused.json["error"]["code"], "auth.invalid_token");

    let ok = login(&app, "USUARIO@example.com", STRONG_PASSWORD).await;
    assert_eq!(ok.status, StatusCode::OK);
    assert_eq!(ok.json["user"]["email"], "usuario@example.com");
    assert_eq!(ok.json["user"]["emailVerified"], true);
    assert!(ok.json["accessToken"].is_string());
    assert!(ok.json["refreshToken"].is_string());
    assert!(ok.json["expiresIn"].as_i64().unwrap_or(0) > 0);
    assert!(!ok.raw.contains("password"));
    assert_eq!(
        ok.headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn politica_de_password_y_credenciales_uniformes(pool: sqlx::PgPool) {
    let app = TestApp::new(pool).await;

    let weak = register(&app, "a@example.com", "corta").await;
    assert_eq!(weak.status, StatusCode::BAD_REQUEST);
    assert_eq!(weak.json["error"]["code"], "validation.password");
    assert_eq!(weak.json["error"]["field"], "password");
    assert!(!weak.raw.contains("corta"));

    let common = register(&app, "a@example.com", "Password123!").await;
    assert_eq!(common.status, StatusCode::BAD_REQUEST);
    assert_eq!(common.json["error"]["code"], "validation.password");

    let bad_email = register(&app, "sin-arroba", STRONG_PASSWORD).await;
    assert_eq!(bad_email.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_email.json["error"]["field"], "email");

    register(&app, "real@example.com", STRONG_PASSWORD).await;
    verify_registered(&app, "real@example.com").await;

    let unknown = login(&app, "nadie@example.com", STRONG_PASSWORD).await;
    let wrong = login(&app, "real@example.com", "Otra-Clave-2026!").await;
    assert_eq!(unknown.status, StatusCode::UNAUTHORIZED);
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    assert_eq!(unknown.json, wrong.json);
    assert_eq!(unknown.json["error"]["code"], "auth.invalid_credentials");
    assert!(!unknown.raw.contains("nadie@example.com"));
}

#[sqlx::test(migrations = "./migrations")]
async fn refresh_rota_y_reutilizacion_revoca_la_familia(pool: sqlx::PgPool) {
    let app = TestApp::new(pool).await;
    let session = register_verify_login(&app, "rota@example.com", STRONG_PASSWORD).await;

    let rotated = app
        .request(
            "POST",
            "/v1/auth/refresh",
            None,
            Some(json!({ "refreshToken": session.refresh })),
        )
        .await;
    assert_eq!(rotated.status, StatusCode::OK);
    let new_access = rotated.json["accessToken"]
        .as_str()
        .expect("access")
        .to_string();
    let new_refresh = rotated.json["refreshToken"]
        .as_str()
        .expect("refresh")
        .to_string();
    assert_ne!(new_refresh, session.refresh);

    // El access token nuevo funciona antes de detectar la reutilización.
    let me = app.request("GET", "/v1/me", Some(&new_access), None).await;
    assert_eq!(me.status, StatusCode::OK);

    // Reutilizar el refresh viejo revoca toda la familia, incluido el nuevo.
    let replay = app
        .request(
            "POST",
            "/v1/auth/refresh",
            None,
            Some(json!({ "refreshToken": session.refresh })),
        )
        .await;
    assert_eq!(replay.status, StatusCode::UNAUTHORIZED);
    assert_eq!(replay.json["error"]["code"], "auth.invalid_refresh");

    let after = app
        .request(
            "POST",
            "/v1/auth/refresh",
            None,
            Some(json!({ "refreshToken": new_refresh })),
        )
        .await;
    assert_eq!(after.status, StatusCode::UNAUTHORIZED);

    let me_after = app.request("GET", "/v1/me", Some(&new_access), None).await;
    assert_eq!(me_after.status, StatusCode::UNAUTHORIZED);
    assert_eq!(me_after.json["error"]["code"], "auth.unauthorized");

    let revoked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM auth_sessions WHERE user_id = $1 AND revoked_at IS NOT NULL",
    )
    .bind(&session.user_id)
    .fetch_one(&app.pool)
    .await
    .expect("contar sesiones");
    assert_eq!(revoked, 1);
}

#[sqlx::test(migrations = "./migrations")]
async fn logout_revoca_sesion_y_sesiones_listadas(pool: sqlx::PgPool) {
    let app = TestApp::new(pool).await;
    let first = register_verify_login(&app, "sesiones@example.com", STRONG_PASSWORD).await;
    let second = login(&app, "sesiones@example.com", STRONG_PASSWORD).await;
    let second_access = second.json["accessToken"]
        .as_str()
        .expect("access")
        .to_string();
    let second_refresh = second.json["refreshToken"]
        .as_str()
        .expect("refresh")
        .to_string();

    let list = app
        .request("GET", "/v1/me/sessions", Some(&first.access), None)
        .await;
    assert_eq!(list.status, StatusCode::OK);
    let sessions = list.json.as_array().expect("array sesiones");
    assert_eq!(sessions.len(), 2);
    assert_eq!(sessions.iter().filter(|s| s["current"] == true).count(), 1);

    let logout = app
        .request(
            "POST",
            "/v1/auth/logout",
            Some(&first.access),
            Some(json!({ "refreshToken": first.refresh })),
        )
        .await;
    assert_eq!(logout.status, StatusCode::NO_CONTENT);
    let me = app
        .request("GET", "/v1/me", Some(&first.access), None)
        .await;
    assert_eq!(me.status, StatusCode::UNAUTHORIZED);
    let refresh = app
        .request(
            "POST",
            "/v1/auth/refresh",
            None,
            Some(json!({ "refreshToken": first.refresh })),
        )
        .await;
    assert_eq!(refresh.status, StatusCode::UNAUTHORIZED);

    // La otra sesión sigue viva hasta "cerrar todas".
    let me_second = app
        .request("GET", "/v1/me", Some(&second_access), None)
        .await;
    assert_eq!(me_second.status, StatusCode::OK);
    let close_all = app
        .request("DELETE", "/v1/me/sessions", Some(&second_access), None)
        .await;
    assert_eq!(close_all.status, StatusCode::NO_CONTENT);
    let me_second_after = app
        .request("GET", "/v1/me", Some(&second_access), None)
        .await;
    assert_eq!(me_second_after.status, StatusCode::UNAUTHORIZED);
    let refresh_second = app
        .request(
            "POST",
            "/v1/auth/refresh",
            None,
            Some(json!({ "refreshToken": second_refresh })),
        )
        .await;
    assert_eq!(refresh_second.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "./migrations")]
async fn recuperacion_password_uniforme_y_revoca_sesiones(pool: sqlx::PgPool) {
    let app = TestApp::new(pool).await;
    let session = register_verify_login(&app, "reset@example.com", STRONG_PASSWORD).await;

    let unknown = app
        .request(
            "POST",
            "/v1/auth/password/forgot",
            None,
            Some(json!({ "email": "noexiste@example.com" })),
        )
        .await;
    assert_eq!(unknown.status, StatusCode::ACCEPTED);
    assert_eq!(
        app.email
            .count_for("password-reset", "noexiste@example.com"),
        0
    );

    let forgot = app
        .request(
            "POST",
            "/v1/auth/password/forgot",
            None,
            Some(json!({ "email": "reset@example.com" })),
        )
        .await;
    assert_eq!(forgot.status, StatusCode::ACCEPTED);
    let token = app
        .email
        .last_token("password-reset", "reset@example.com")
        .expect("token reset");

    let weak = app
        .request(
            "POST",
            "/v1/auth/password/reset",
            None,
            Some(json!({ "token": token, "password": "debil" })),
        )
        .await;
    assert_eq!(weak.status, StatusCode::BAD_REQUEST);
    assert_eq!(weak.json["error"]["code"], "validation.password");

    let new_password = "Nueva-Clave-2026!";
    let reset = app
        .request(
            "POST",
            "/v1/auth/password/reset",
            None,
            Some(json!({ "token": token, "password": new_password })),
        )
        .await;
    assert_eq!(reset.status, StatusCode::NO_CONTENT);
    let replay = app
        .request(
            "POST",
            "/v1/auth/password/reset",
            None,
            Some(json!({ "token": token, "password": new_password })),
        )
        .await;
    assert_eq!(replay.status, StatusCode::BAD_REQUEST);
    assert_eq!(replay.json["error"]["code"], "auth.invalid_token");

    let old_access = app
        .request("GET", "/v1/me", Some(&session.access), None)
        .await;
    assert_eq!(old_access.status, StatusCode::UNAUTHORIZED);
    let old_login = login(&app, "reset@example.com", STRONG_PASSWORD).await;
    assert_eq!(old_login.status, StatusCode::UNAUTHORIZED);
    let new_login = login(&app, "reset@example.com", new_password).await;
    assert_eq!(new_login.status, StatusCode::OK);
}

#[sqlx::test(migrations = "./migrations")]
async fn token_verificacion_expirado_es_rechazado(pool: sqlx::PgPool) {
    let app = TestApp::new(pool).await;
    register(&app, "expira@example.com", STRONG_PASSWORD).await;
    let token = app
        .email
        .last_token("verification", "expira@example.com")
        .expect("token");
    sqlx::query("UPDATE email_verification_tokens SET expires_at = now() - interval '1 minute'")
        .execute(&app.pool)
        .await
        .expect("expirar token");
    let response = app
        .request(
            "POST",
            "/v1/auth/verify-email",
            None,
            Some(json!({ "token": token })),
        )
        .await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    assert_eq!(response.json["error"]["code"], "auth.invalid_token");
}

#[sqlx::test(migrations = "./migrations")]
async fn bloqueo_temporal_tras_umbral_de_fallos(pool: sqlx::PgPool) {
    let config = Config {
        lockout_threshold: 3,
        lockout_duration_secs: 60,
        ..Config::default()
    };
    let app = TestApp::with_config(pool, config).await;
    register_verify_login(&app, "lock@example.com", STRONG_PASSWORD).await;

    for attempt in 1..=2 {
        let response = login(&app, "lock@example.com", "Mala-Clave-2026!").await;
        assert_eq!(
            response.status,
            StatusCode::UNAUTHORIZED,
            "intento {attempt}"
        );
    }
    let third = login(&app, "lock@example.com", "Mala-Clave-2026!").await;
    assert_eq!(third.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(third.json["error"]["code"], "auth.locked");
    assert!(third.headers.contains_key(header::RETRY_AFTER));

    // Incluso con la contraseña correcta, el bloqueo sigue activo.
    let blocked = login(&app, "lock@example.com", STRONG_PASSWORD).await;
    assert_eq!(blocked.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(blocked.json["error"]["code"], "auth.locked");
}

#[sqlx::test(migrations = "./migrations")]
async fn rate_limit_por_ip_en_auth_devuelve_429(pool: sqlx::PgPool) {
    let config = Config {
        rate_limit_auth_per_min: 2,
        ..Config::default()
    };
    let app = TestApp::with_config(pool, config).await;

    for _ in 0..2 {
        let response = register(&app, "rate@example.com", "corta").await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST);
    }
    let limited = register(&app, "rate@example.com", "corta").await;
    assert_eq!(limited.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(limited.json["error"]["code"], "rate_limited");
    assert!(limited.headers.contains_key(header::RETRY_AFTER));
}

#[sqlx::test(migrations = "./migrations")]
async fn cabeceras_de_seguridad_y_errores_estables(pool: sqlx::PgPool) {
    let app = TestApp::new(pool).await;
    let health = app.request("GET", "/v1/health", None, None).await;
    assert_eq!(health.status, StatusCode::OK);
    assert_eq!(health.json["status"], "ok");
    assert_eq!(
        health
            .headers
            .get("x-content-type-options")
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    assert_eq!(
        health
            .headers
            .get("x-frame-options")
            .and_then(|v| v.to_str().ok()),
        Some("DENY")
    );
    assert!(health.headers.get("strict-transport-security").is_some());

    let no_auth = app.request("GET", "/v1/me", None, None).await;
    assert_eq!(no_auth.status, StatusCode::UNAUTHORIZED);
    assert_eq!(no_auth.json["error"]["code"], "auth.unauthorized");
    assert_eq!(
        no_auth
            .headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );

    let malformed = app
        .request(
            "POST",
            "/v1/auth/register",
            None,
            Some(json!({ "email": 5 })),
        )
        .await;
    assert_eq!(malformed.status, StatusCode::BAD_REQUEST);
    assert!(malformed.json["error"]["code"].is_string());
    assert!(malformed.json["error"]["message"].is_string());
}

/// Quien pierde el código de verificación no puede pedir otro: restablecer la
/// contraseña, que también exige acceso al correo, debe desbloquear la cuenta.
#[sqlx::test(migrations = "./migrations")]
async fn restablecer_la_contrasena_verifica_el_correo(pool: sqlx::PgPool) {
    let app = TestApp::new(pool).await;
    register(&app, "perdido@example.com", STRONG_PASSWORD).await;
    let blocked = login(&app, "perdido@example.com", STRONG_PASSWORD).await;
    assert_eq!(blocked.json["error"]["code"], "auth.email_not_verified");

    app.request(
        "POST",
        "/v1/auth/password/forgot",
        None,
        Some(json!({ "email": "perdido@example.com" })),
    )
    .await;
    let token = app
        .email
        .last_token("password-reset", "perdido@example.com")
        .expect("código de recuperación");
    let reset = app
        .request(
            "POST",
            "/v1/auth/password/reset",
            None,
            Some(json!({ "token": token, "password": "OtraClaveSegura9!" })),
        )
        .await;
    assert!(reset.status.is_success(), "{}", reset.raw);

    let entered = login(&app, "perdido@example.com", "OtraClaveSegura9!").await;
    assert_eq!(entered.status, StatusCode::OK, "{}", entered.raw);
}
