//! Test de integración del slice Tags + Categorías (RF-03, RF-04).
//!
//! Verifica la invariante D-14 en el mundo real: crear un prompt con tags
//! mezclados (nuevos + existentes) y una categoría deja la base consistente,
//! todo en una sola transacción. Usa SQLite real en archivo temporal (D-23).

use std::sync::Arc;

use promptvault_lib::domain::errors::MAX_TAGS_PER_PROMPT;
use promptvault_lib::dto::{CaptureSource, CreatePromptInput, IdString};
use promptvault_lib::infrastructure::clock::SystemClock;
use promptvault_lib::infrastructure::db::Database;
use promptvault_lib::infrastructure::migrator;
use promptvault_lib::services::PromptWriter;

/// Abre una base temporal real, la migra y devuelve un `PromptWriter` listo.
async fn writer() -> (PromptWriter, tempfile::TempDir) {
    let dir = tempfile::TempDir::new().expect("crear directorio temporal");
    let db_path = dir.path().join("test.db");

    let db = Database::open(&db_path).await.expect("abrir base temporal");
    migrator::ensure_schema(db.pool(), &db_path, &SystemClock)
        .await
        .expect("migrar base temporal");

    (PromptWriter::new(db, Arc::new(SystemClock)), dir)
}

fn input(body: &str, tags: &[&str], category_id: Option<i64>) -> CreatePromptInput {
    CreatePromptInput {
        title: None,
        body: body.to_string(),
        tags: tags.iter().map(|tag| (*tag).to_string()).collect(),
        category_id: category_id.map(|id| IdString(id.to_string())),
        source: CaptureSource::Editor,
    }
}

#[tokio::test]
async fn create_prompt_persists_tags_and_category() {
    let (writer, _dir) = writer().await;
    let pool = writer.db().pool();

    // Categoría padre preexistente, como la crearía `category_create`.
    sqlx::query(
        "INSERT INTO category (uuid, parent_id, name, slug, path, sort_order, created_at, updated_at)
         VALUES ('cat-escritura', NULL, 'Escritura', 'escritura', '/', 0,
                 '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .execute(pool)
    .await
    .expect("insertar categoría");

    let category_id: i64 = sqlx::query_scalar("SELECT id FROM category WHERE name = 'Escritura'")
        .fetch_one(pool)
        .await
        .expect("leer id de categoría");

    // Primera creación: introduce los tags "Email" y "Formal".
    writer
        .create(input(
            "Responde un email formal",
            &["Email", "Formal"],
            Some(category_id),
        ))
        .await
        .expect("crear primer prompt");

    // Segunda creación: reusa "Email" (con otra capitalización) y agrega "Marketing".
    writer
        .create(input(
            "Campaña de venta por email",
            &["email", "Marketing"],
            Some(category_id),
        ))
        .await
        .expect("crear segundo prompt");

    // RN-09: el vocabulario tiene exactamente 3 tags, sin duplicar "email".
    let tag_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tag")
        .fetch_one(pool)
        .await
        .expect("contar tags");
    assert_eq!(tag_count, 3, "debe haber 3 tags: Email, Formal, Marketing");

    // D-34: el tag reusado suma uso; los nuevos quedan en 1.
    let email_usage: i64 =
        sqlx::query_scalar("SELECT usage_count FROM tag WHERE name = 'email' COLLATE NOCASE")
            .fetch_one(pool)
            .await
            .expect("leer uso de Email");
    assert_eq!(email_usage, 2, "Email se asignó dos veces");

    // RN-02: prompt_tag tiene 2 (primer prompt) + 2 (segundo) = 4 filas.
    let link_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM prompt_tag")
        .fetch_one(pool)
        .await
        .expect("contar prompt_tag");
    assert_eq!(link_count, 4, "2 asignaciones del primero + 2 del segundo");

    // RF-03: la categoría quedó asignada en ambos prompts.
    let categorized: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM prompt WHERE category_id = ?")
        .bind(category_id)
        .fetch_one(pool)
        .await
        .expect("contar prompts categorizados");
    assert_eq!(categorized, 2, "ambos prompts tienen la categoría asignada");

    // El FTS indexó el nombre de la categoría (antes quedaba siempre vacío).
    let fts_hits: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM prompt_fts WHERE prompt_fts MATCH 'Escritura'")
            .fetch_one(pool)
            .await
            .expect("contar hits FTS");
    assert_eq!(fts_hits, 2, "el FTS debe encontrar por nombre de categoría");
}

#[tokio::test]
async fn create_prompt_without_category_leaves_null() {
    let (writer, _dir) = writer().await;
    let pool = writer.db().pool();

    writer
        .create(input("Sin categoría", &[], None))
        .await
        .expect("crear prompt sin categoría");

    let null_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM prompt WHERE category_id IS NULL")
            .fetch_one(pool)
            .await
            .expect("contar category_id NULL");
    assert_eq!(null_count, 1);
}

#[tokio::test]
async fn create_prompt_with_unknown_category_fails_without_partial_state() {
    let (writer, _dir) = writer().await;
    let pool = writer.db().pool();

    let outcome = writer
        .create(input(
            "Categoría inexistente",
            &["Tag huérfano"],
            Some(9999),
        ))
        .await;

    assert!(outcome.is_err(), "debe rechazar categoría inexistente");

    // D-14: la transacción abortó y no quedó ningún estado parcial.
    let prompts: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM prompt")
        .fetch_one(pool)
        .await
        .expect("contar prompts");
    assert_eq!(prompts, 0, "no se insertó el prompt");

    let tags: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tag")
        .fetch_one(pool)
        .await
        .expect("contar tags");
    assert_eq!(tags, 0, "no se insertó el tag huérfano");
}

#[tokio::test]
async fn create_prompt_rejects_more_tags_than_the_limit() {
    let (writer, _dir) = writer().await;

    // RN-09: un tag de más que el tope del dominio se rechaza antes de abrir la
    // transacción, con el código `tag.too_many`.
    let too_many: Vec<String> = (0..=MAX_TAGS_PER_PROMPT)
        .map(|index| format!("tag-{index}"))
        .collect();
    let outcome = writer
        .create(CreatePromptInput {
            title: None,
            body: "Exceso de tags".to_string(),
            tags: too_many,
            category_id: None,
            source: CaptureSource::Editor,
        })
        .await;

    let error = outcome.expect_err("debe rechazar más tags que el límite");
    assert_eq!(error.code, "tag.too_many", "el código es la clave i18n");
}

#[tokio::test]
async fn create_prompt_at_the_exact_tag_limit_succeeds() {
    let (writer, _dir) = writer().await;
    let pool = writer.db().pool();

    // RN-09: el límite exacto es válido; uno más cae del otro lado.
    let at_limit: Vec<String> = (0..MAX_TAGS_PER_PROMPT)
        .map(|index| format!("tag-{index}"))
        .collect();
    writer
        .create(CreatePromptInput {
            title: None,
            body: "Justo en el límite".to_string(),
            tags: at_limit,
            category_id: None,
            source: CaptureSource::Editor,
        })
        .await
        .expect("crear prompt con exactamente el límite de tags");

    let tags: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tag")
        .fetch_one(pool)
        .await
        .expect("contar tags");
    assert_eq!(
        tags, MAX_TAGS_PER_PROMPT as i64,
        "el límite exacto se persiste completo"
    );
}

#[tokio::test]
async fn create_prompt_over_tag_limit_leaves_no_partial_state() {
    let (writer, _dir) = writer().await;
    let pool = writer.db().pool();

    // El rechazo por exceso de tags ocurre antes de la tx (D-14), así que no
    // puede quedar ni prompt ni vocabulario escrito a medias.
    let too_many: Vec<String> = (0..=MAX_TAGS_PER_PROMPT)
        .map(|index| format!("tag-{index}"))
        .collect();
    let outcome = writer
        .create(CreatePromptInput {
            title: None,
            body: "Exceso de tags".to_string(),
            tags: too_many,
            category_id: None,
            source: CaptureSource::Editor,
        })
        .await;
    assert!(outcome.is_err());

    let prompts: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM prompt")
        .fetch_one(pool)
        .await
        .expect("contar prompts");
    assert_eq!(prompts, 0, "no se insertó ningún prompt");

    let tags: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tag")
        .fetch_one(pool)
        .await
        .expect("contar tags");
    assert_eq!(tags, 0, "no se insertó ningún tag");
}

#[tokio::test]
async fn create_prompt_counts_deduplicated_tags_against_the_limit() {
    let (writer, _dir) = writer().await;

    // La deduplicación (insensible a mayúsculas) corre antes del chequeo del
    // tope, así que repetir un nombre no consume lugares del límite.
    let mut tags: Vec<String> = Vec::new();
    for index in 0..MAX_TAGS_PER_PROMPT {
        tags.push(format!("tag-{index}"));
    }
    // Duplicados de otros tantos nombres: la lista cruda supera el límite, la
    // canónica no.
    for index in 0..MAX_TAGS_PER_PROMPT {
        tags.push(format!("TAG-{index}"));
    }

    writer
        .create(CreatePromptInput {
            title: None,
            body: "Deduplicado".to_string(),
            tags,
            category_id: None,
            source: CaptureSource::Editor,
        })
        .await
        .expect("la lista deduplicada respeta el límite");
}

/// `tag.name` es UNIQUE en todos los estados. Un tag en papelera con el mismo
/// nombre hacía chocar el INSERT y el prompt no se podía guardar nunca; ahora
/// usarlo de nuevo lo devuelve al vocabulario activo.
#[tokio::test]
async fn reusar_un_tag_en_papelera_lo_reactiva() {
    let (writer, _dir) = writer().await;
    let pool = writer.db().pool();

    writer
        .create(input("primero", &["Archivado"], None))
        .await
        .expect("crear con el tag");
    sqlx::query("UPDATE tag SET status = 'trashed' WHERE name = 'Archivado'")
        .execute(pool)
        .await
        .expect("mandar el tag a la papelera");

    writer
        .create(input("segundo", &["archivado"], None))
        .await
        .expect("reusar el nombre de un tag en papelera no debe fallar");

    let (filas, status, usos): (i64, String, i64) =
        sqlx::query_as("SELECT COUNT(*), MAX(status), MAX(usage_count) FROM tag")
            .fetch_one(pool)
            .await
            .expect("leer tag");
    assert_eq!((filas, status.as_str(), usos), (1, "active", 2));
}
