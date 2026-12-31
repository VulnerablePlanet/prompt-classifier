//! Tests de integración del migrador (D-20) sobre SQLite real en archivo.
//!
//! Cubren lo que el arranque necesita garantizar: que la 0003 repara árboles
//! de categorías ya guardados con el formato viejo, que un downgrade de la app
//! no arranca sobre un esquema desconocido, que una migración alterada se
//! detecta y que el backup previo es una base válida.

use promptvault_lib::infrastructure::clock::SystemClock;
use promptvault_lib::infrastructure::db::Database;
use promptvault_lib::infrastructure::migrator::{self, MigrationOutcome, MIGRATIONS};

/// Base temporal migrada solo hasta `version`, como la dejaría una versión
/// anterior de la app.
async fn base_en_version(version: i64) -> (Database, std::path::PathBuf, tempfile::TempDir) {
    let dir = tempfile::TempDir::new().expect("crear directorio temporal");
    let db_path = dir.path().join("test.db");
    let db = Database::open(&db_path).await.expect("abrir base temporal");

    sqlx::query(
        "CREATE TABLE schema_version (
            version INTEGER PRIMARY KEY, name TEXT NOT NULL,
            checksum TEXT NOT NULL, applied_at TEXT NOT NULL)",
    )
    .execute(db.pool())
    .await
    .expect("crear schema_version");

    for migration in MIGRATIONS.iter().filter(|m| m.version <= version) {
        sqlx::raw_sql(migration.sql)
            .execute(db.pool())
            .await
            .expect("aplicar migración previa");
        sqlx::query("INSERT INTO schema_version VALUES (?1, ?2, ?3, '2026-01-01T00:00:00Z')")
            .bind(migration.version)
            .bind(migration.name)
            .bind(migration.checksum)
            .execute(db.pool())
            .await
            .expect("registrar migración previa");
    }

    (db, db_path, dir)
}

async fn insertar_categoria(db: &Database, id: i64, parent: Option<i64>, name: &str, path: &str) {
    sqlx::query(
        "INSERT INTO category (id, uuid, parent_id, name, slug, path, sort_order, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?4, ?5, 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .bind(id)
    .bind(format!("uuid-{id}"))
    .bind(parent)
    .bind(name)
    .bind(path)
    .execute(db.pool())
    .await
    .expect("insertar categoría legada");
}

#[tokio::test]
async fn la_0003_reconstruye_paths_y_desduplica_raices() {
    let (db, db_path, _dir) = base_en_version(2).await;

    // Formato viejo: toda raíz con path '/', hijos sin el id de su raíz, y dos
    // raíces que solo difieren en capitalización (RN-10 no se aplicaba).
    insertar_categoria(&db, 1, None, "Escritura", "/").await;
    insertar_categoria(&db, 2, None, "Código", "/").await;
    insertar_categoria(&db, 3, Some(1), "General", "/3/").await;
    insertar_categoria(&db, 4, Some(2), "General", "/4/").await;
    insertar_categoria(&db, 5, Some(3), "Emails", "/3/5/").await;
    insertar_categoria(&db, 6, None, "escritura", "/").await;

    let outcome = migrator::ensure_schema(db.pool(), &db_path, &SystemClock)
        .await
        .expect("migrar a la última versión");
    assert!(matches!(
        outcome,
        MigrationOutcome::Migrated { from: 2, .. }
    ));

    let filas: Vec<(i64, String, String)> =
        sqlx::query_as("SELECT id, name, path FROM category ORDER BY path")
            .fetch_all(db.pool())
            .await
            .expect("leer categorías");

    assert_eq!(
        filas,
        vec![
            (1, "Escritura".to_string(), "/1/".to_string()),
            (3, "General".to_string(), "/1/3/".to_string()),
            (5, "Emails".to_string(), "/1/3/5/".to_string()),
            (2, "Código".to_string(), "/2/".to_string()),
            (4, "General".to_string(), "/2/4/".to_string()),
            (6, "escritura (6)".to_string(), "/6/".to_string()),
        ],
        "orden jerárquico por path y la raíz duplicada renombrada"
    );

    // El índice parcial ya impide nuevas raíces duplicadas a nivel de base.
    let duplicada = sqlx::query(
        "INSERT INTO category (uuid, parent_id, name, slug, path, created_at, updated_at)
         VALUES ('x', NULL, 'ESCRITURA', 'escritura', '/', 'x', 'x')",
    )
    .execute(db.pool())
    .await;
    assert!(
        duplicada.is_err(),
        "la base debe rechazar raíces duplicadas"
    );
}

#[tokio::test]
async fn la_0004_rellena_ulids_y_crea_outbox_y_sync_state() {
    let (db, db_path, _dir) = base_en_version(3).await;
    insertar_categoria(&db, 1, None, "Escritura", "/1/").await;
    sqlx::query(
        "INSERT INTO tag (id, uuid, name, slug, color, usage_count, status, created_at, updated_at)
         VALUES (1, 'tag-1', 'Rust', 'rust', NULL, 1, 'active',
                 '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .execute(db.pool())
    .await
    .expect("insertar tag legado");
    sqlx::query(
        "INSERT INTO prompt
            (id, uuid, category_id, current_version_number, title, body_preview,
             status, is_favorite, use_count, created_at, updated_at)
         VALUES (1, 'prompt-1', 1, 1, 'Título', 'Cuerpo', 'active', 0, 0,
                 '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .execute(db.pool())
    .await
    .expect("insertar prompt legado");
    sqlx::query(
        "INSERT INTO prompt_version
            (id, prompt_id, version_number, title, body, body_size, token_estimate,
             change_kind, editor_note, created_at)
         VALUES (1, 1, 1, 'Título', 'Cuerpo', 6, 2, 'initial', NULL,
                 '2026-01-01T00:00:00Z')",
    )
    .execute(db.pool())
    .await
    .expect("insertar versión legada");
    sqlx::query(
        "INSERT INTO prompt_tag (prompt_id, tag_id, assigned_at)
         VALUES (1, 1, '2026-01-01T00:00:00Z')",
    )
    .execute(db.pool())
    .await
    .expect("insertar enlace legado");

    let outcome = migrator::ensure_schema(db.pool(), &db_path, &SystemClock)
        .await
        .expect("migrar a la versión 4");
    assert!(matches!(
        outcome,
        MigrationOutcome::Migrated { from: 3, to: 4 }
    ));

    const CROCKFORD: &str = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let mut all_sync_ids = std::collections::HashSet::new();
    for table in ["prompt", "category", "tag", "prompt_version", "prompt_tag"] {
        let sql = format!("SELECT sync_id FROM {table}");
        let ids: Vec<Option<String>> = sqlx::query_scalar(&sql)
            .fetch_all(db.pool())
            .await
            .expect("leer sync_id");
        assert_eq!(ids.len(), 1, "una fila legada en {table}");
        let sync_id = ids[0].clone().expect("sync_id backfilleado");
        assert_eq!(sync_id.len(), 26, "ULID de 26 caracteres en {table}");
        assert!(
            sync_id
                .bytes()
                .all(|byte| CROCKFORD.as_bytes().contains(&byte)),
            "sync_id fuera de Crockford Base32 en {table}: {sync_id}"
        );
        assert!(
            all_sync_ids.insert(sync_id),
            "sync_id duplicado entre tablas en {table}"
        );

        let rev: i64 = sqlx::query_scalar(&format!("SELECT rev FROM {table} LIMIT 1"))
            .fetch_one(db.pool())
            .await
            .expect("leer rev");
        assert_eq!(rev, 1, "rev inicial en {table}");
        let deleted: i64 = sqlx::query_scalar(&format!(
            "SELECT COUNT(*) FROM {table} WHERE deleted_at IS NOT NULL"
        ))
        .fetch_one(db.pool())
        .await
        .expect("contar deleted_at");
        assert_eq!(deleted, 0, "sin tombstones en {table}");
    }
    assert_eq!(all_sync_ids.len(), 5);

    let (uuid, path): (String, String) = sqlx::query_as(
        "SELECT p.uuid, c.path FROM prompt p JOIN category c ON c.id = p.category_id
         WHERE p.id = 1",
    )
    .fetch_one(db.pool())
    .await
    .expect("datos legados intactos");
    assert_eq!(uuid, "prompt-1");
    assert_eq!(path, "/1/");

    let state_rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sync_state")
        .fetch_one(db.pool())
        .await
        .expect("contar sync_state");
    assert_eq!(state_rows, 1, "sync_state es una fila única");
    let (device_id, cursor, last_sync_at, last_error): (
        String,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as("SELECT device_id, cursor, last_sync_at, last_error FROM sync_state")
        .fetch_one(db.pool())
        .await
        .expect("leer sync_state");
    assert_eq!(device_id.len(), 26);
    assert!(device_id
        .bytes()
        .all(|byte| CROCKFORD.as_bytes().contains(&byte)));
    assert_eq!((cursor, last_sync_at, last_error), (None, None, None));

    let outbox_rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM outbox")
        .fetch_one(db.pool())
        .await
        .expect("contar outbox");
    assert_eq!(outbox_rows, 0, "la migración no inventa operaciones");

    let invalid_entity = sqlx::query(
        "INSERT INTO outbox
            (op_id, entity_type, entity_sync_id, rev, payload, state, created_at, updated_at)
         VALUES ('op-1', 'desconocida', 'sync-1', 1, '{}', 'pending', 't', 't')",
    )
    .execute(db.pool())
    .await;
    assert!(
        invalid_entity.is_err(),
        "outbox rechaza entidades fuera del contrato"
    );
}

#[tokio::test]
async fn una_base_de_una_version_mas_nueva_no_arranca() {
    let (db, db_path, _dir) = base_en_version(i64::MAX).await;
    sqlx::query("INSERT INTO schema_version VALUES (9999, 'futura', 'x', 'x')")
        .execute(db.pool())
        .await
        .expect("simular migración futura");

    let error = migrator::ensure_schema(db.pool(), &db_path, &SystemClock)
        .await
        .expect_err("un downgrade debe abortar el arranque");
    assert_eq!(error.code, "migration.newer_schema");
}

#[tokio::test]
async fn una_migracion_alterada_se_detecta() {
    let (db, db_path, _dir) = base_en_version(i64::MAX).await;
    sqlx::query("UPDATE schema_version SET checksum = 'alterado' WHERE version = 1")
        .execute(db.pool())
        .await
        .expect("alterar checksum");

    let error = migrator::ensure_schema(db.pool(), &db_path, &SystemClock)
        .await
        .expect_err("el checksum alterado debe abortar el arranque");
    assert_eq!(error.code, "migration.checksum_mismatch");
}

#[tokio::test]
async fn el_backup_previo_es_una_base_valida_con_los_datos() {
    let (db, db_path, _dir) = base_en_version(2).await;
    insertar_categoria(&db, 1, None, "Escritura", "/").await;

    migrator::ensure_schema(db.pool(), &db_path, &SystemClock)
        .await
        .expect("migrar");

    let backups: Vec<std::path::PathBuf> = std::fs::read_dir(db_path.with_file_name("backups"))
        .expect("leer directorio de backups")
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .collect();
    assert_eq!(backups.len(), 1, "un backup por arranque con migraciones");

    let copia = Database::open(backups.first().expect("backup"))
        .await
        .expect("abrir backup");
    let (version, path): (i64, String) = sqlx::query_as(
        "SELECT (SELECT MAX(version) FROM schema_version), path FROM category WHERE id = 1",
    )
    .fetch_one(copia.pool())
    .await
    .expect("leer backup");
    assert_eq!(version, 2, "el backup es el estado ANTERIOR a migrar");
    assert_eq!(path, "/");
}

#[tokio::test]
async fn detecta_invariante_rota_incluso_sin_migraciones_pendientes() {
    let (db, db_path, _dir) = base_en_version(i64::MAX).await;

    sqlx::query("DROP TABLE prompt_fts")
        .execute(db.pool())
        .await
        .expect("simular pérdida de tabla FTS");

    let error = migrator::ensure_schema(db.pool(), &db_path, &SystemClock)
        .await
        .expect_err("debe detectar la tabla faltante aunque no haya migraciones pendientes");
    assert_eq!(error.code, "migration.invariant");
}

#[tokio::test]
async fn la_primera_instalacion_no_crea_un_backup_vacio() {
    let dir = tempfile::TempDir::new().expect("crear directorio temporal");
    let db_path = dir.path().join("test.db");
    let db = Database::open(&db_path).await.expect("abrir base nueva");

    let outcome = migrator::ensure_schema(db.pool(), &db_path, &SystemClock)
        .await
        .expect("migrar base nueva");
    assert!(matches!(
        outcome,
        MigrationOutcome::Migrated { from: 0, .. }
    ));

    let backups_dir = db_path.with_file_name("backups");
    let backups = std::fs::read_dir(&backups_dir).map_or(0, |entries| entries.count());
    assert_eq!(
        backups, 0,
        "una base nueva no tiene datos que respaldar antes de migrar"
    );
}

#[tokio::test]
async fn restore_latest_backup_recupera_una_base_corrupta() {
    let (db, db_path, _dir) = base_en_version(2).await;
    insertar_categoria(&db, 1, None, "Escritura", "/").await;

    migrator::ensure_schema(db.pool(), &db_path, &SystemClock)
        .await
        .expect("migrar y generar backup");

    // Simular corrupción de checksum tras el arranque.
    sqlx::query("UPDATE schema_version SET checksum = 'roto' WHERE version = 1")
        .execute(db.pool())
        .await
        .expect("alterar checksum");
    db.pool().close().await;
    drop(db);

    let restored = migrator::restore_latest_backup(&db_path).expect("restaurar backup");
    assert!(restored, "debe encontrar y restaurar el backup previo");

    let db_restaurada = Database::open(&db_path).await.expect("reabrir base");
    let outcome = migrator::ensure_schema(db_restaurada.pool(), &db_path, &SystemClock)
        .await
        .expect("re-migrar sobre el respaldo limpio");
    assert!(matches!(
        outcome,
        MigrationOutcome::Migrated { from: 2, .. }
    ));
}

/// Regresión: con varias conexiones ociosas, el pool las reparte por turnos. Si
/// cada migración pide la suya, la 0004 (`RENAME COLUMN revision`) puede caer en
/// una conexión que guarda en memoria el esquema de la 0001 y falla con
/// `no such column: "revision"`. Con carga de CPU bastaba para romper el primer
/// arranque; aquí las conexiones se abren a propósito para no depender del azar.
#[tokio::test]
async fn una_base_nueva_migra_con_cualquier_numero_de_conexiones_ociosas() {
    for conexiones in 1..=8 {
        let dir = tempfile::TempDir::new().expect("crear directorio temporal");
        let db_path = dir.path().join("test.db");
        let db = Database::open(&db_path).await.expect("abrir base temporal");

        let mut abiertas = Vec::new();
        for _ in 0..conexiones {
            abiertas.push(db.pool().acquire().await.expect("abrir conexión"));
        }
        for conexion in abiertas {
            // `drop` devuelve la conexión en segundo plano; se espera
            // a que esté ociosa para fijar el orden de la cola.
            let ociosas = db.pool().num_idle();
            drop(conexion);
            while db.pool().num_idle() == ociosas {
                tokio::task::yield_now().await;
            }
        }

        let outcome = migrator::ensure_schema(db.pool(), &db_path, &SystemClock)
            .await
            .unwrap_or_else(|error| panic!("con {conexiones} conexiones: {error:?}"));
        assert!(matches!(
            outcome,
            MigrationOutcome::Migrated { from: 0, .. }
        ));
    }
}
