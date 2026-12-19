//! Tests de integración del ciclo de vida completo de prompts (H-02).
//!
//! Verifica listar con filtros, leer detalle + historial de versiones, editar
//! (creando v2 y reindexando FTS5), restaurar versión histórica, favoritos,
//! papelera/restauración/borrado definitivo y registro idempotente de uso.

use std::sync::Arc;

use promptvault_lib::dto::{
    CaptureSource, CreateCategoryInput, CreatePromptInput, IdString, PromptListQuery,
    RecordUsageInput, RestoreVersionInput, SearchQuery, UpdatePromptInput, UsageKind,
};
use promptvault_lib::infrastructure::clock::SystemClock;
use promptvault_lib::infrastructure::db::Database;
use promptvault_lib::infrastructure::migrator;
use promptvault_lib::services::{CategoryService, PromptReader, PromptWriter, SearchService};

struct Harness {
    writer: PromptWriter,
    reader: PromptReader,
    search: SearchService,
    categories: CategoryService,
    _dir: tempfile::TempDir,
}

async fn setup() -> Harness {
    let dir = tempfile::TempDir::new().expect("crear directorio temporal");
    let db_path = dir.path().join("test.db");
    let db = Database::open(&db_path).await.expect("abrir base");
    migrator::ensure_schema(db.pool(), &db_path, &SystemClock)
        .await
        .expect("migrar base");

    let clock = Arc::new(SystemClock);
    Harness {
        writer: PromptWriter::new(db.clone(), clock.clone()),
        reader: PromptReader::new(db.clone()),
        search: SearchService::new(db.clone()),
        categories: CategoryService::new(db, clock),
        _dir: dir,
    }
}

#[tokio::test]
async fn list_filters_by_category_subtree_favorites_and_trash() {
    let h = setup().await;

    let root = h
        .categories
        .create(CreateCategoryInput {
            name: "Código".to_string(),
            parent_id: None,
        })
        .await
        .expect("crear raíz");
    let child = h
        .categories
        .create(CreateCategoryInput {
            name: "Rust".to_string(),
            parent_id: Some(root.id.clone()),
        })
        .await
        .expect("crear subcategoría");

    let p1 = h
        .writer
        .create(CreatePromptInput {
            title: Some("Ownership".to_string()),
            body: "Explica borrow checker paso a paso".to_string(),
            tags: vec!["rust".to_string()],
            category_id: Some(child.id.clone()),
            source: CaptureSource::Editor,
        })
        .await
        .expect("crear p1");
    let p2 = h
        .writer
        .create(CreatePromptInput {
            title: Some("General".to_string()),
            body: "Prompt sin categoría".to_string(),
            tags: vec![],
            category_id: None,
            source: CaptureSource::Editor,
        })
        .await
        .expect("crear p2");

    // Marcar p1 como favorito y mandar p2 a papelera.
    h.writer
        .toggle_favorite(&IdString(p1.id.to_string()))
        .await
        .expect("marcar favorito");
    h.writer
        .trash(&IdString(p2.id.to_string()))
        .await
        .expect("enviar a papelera");

    // Filtro por categoría padre incluye subcategoría hija.
    let by_root = h
        .reader
        .list(PromptListQuery {
            category_id: Some(root.id),
            favorites_only: false,
            trashed_only: false,
            limit: None,
            offset: None,
        })
        .await
        .expect("listar por raíz");
    assert_eq!(by_root.items.len(), 1);
    assert_eq!(by_root.items[0].title, "Ownership");

    // Filtro de favoritos solo devuelve p1.
    let favs = h
        .reader
        .list(PromptListQuery {
            category_id: None,
            favorites_only: true,
            trashed_only: false,
            limit: None,
            offset: None,
        })
        .await
        .expect("listar favoritos");
    assert_eq!(favs.items.len(), 1);
    assert!(favs.items[0].is_favorite);

    // Papelera devuelve p2.
    let trashed = h
        .reader
        .list(PromptListQuery {
            category_id: None,
            favorites_only: false,
            trashed_only: true,
            limit: None,
            offset: None,
        })
        .await
        .expect("listar papelera");
    assert_eq!(trashed.items.len(), 1);
    assert_eq!(trashed.items[0].title, "General");
}

#[tokio::test]
async fn get_update_and_restore_version_preserve_immutable_history_and_reindex_fts() {
    let h = setup().await;

    let created = h
        .writer
        .create(CreatePromptInput {
            title: Some("Resumen inicial".to_string()),
            body: "Contenido alfa original".to_string(),
            tags: vec!["alfa".to_string(), "borrador".to_string()],
            category_id: None,
            source: CaptureSource::Editor,
        })
        .await
        .expect("crear");
    let id = IdString(created.id.to_string());

    // Editar creando v2 y cambiando tags.
    let updated = h
        .writer
        .update(UpdatePromptInput {
            id: id.clone(),
            title: Some("Resumen editado".to_string()),
            body: "Contenido beta actualizado".to_string(),
            tags: vec!["beta".to_string()],
            category_id: None,
            editor_note: Some("Reescritura".to_string()),
        })
        .await
        .expect("editar");
    assert_eq!(updated.current_version_number, 2);

    // FTS5 ya no encuentra "alfa" pero sí "beta".
    let old_hits = h
        .search
        .search(SearchQuery {
            text: Some("alfa".to_string()),
            limit: None,
            offset: None,
        })
        .await
        .expect("buscar alfa");
    assert!(old_hits.items.is_empty());

    let new_hits = h
        .search
        .search(SearchQuery {
            text: Some("beta".to_string()),
            limit: None,
            offset: None,
        })
        .await
        .expect("buscar beta");
    assert_eq!(new_hits.items.len(), 1);

    // El conteo de 'alfa' bajó a 0 al desvincularlo.
    let alfa_count: i64 = sqlx::query_scalar("SELECT usage_count FROM tag WHERE name = 'alfa'")
        .fetch_one(h.writer.db().pool())
        .await
        .expect("leer usage_count alfa");
    assert_eq!(alfa_count, 0);

    // Restaurar v1 crea v3 sin borrar v1 ni v2.
    let restored = h
        .writer
        .restore_version(RestoreVersionInput {
            prompt_id: id.clone(),
            version_number: IdString("1".to_string()),
        })
        .await
        .expect("restaurar v1");
    assert_eq!(restored.current_version_number, 3);

    let detail = h.reader.get(&id).await.expect("leer detalle");
    assert_eq!(detail.body, "Contenido alfa original");
    assert_eq!(detail.versions.len(), 3);
    assert_eq!(detail.versions[0].version_number.0, "3");
    assert_eq!(detail.versions[0].change_kind, "restore");
}

#[tokio::test]
async fn restore_version_propagates_category_read_error_and_rolls_back() {
    let h = setup().await;
    let category = h
        .categories
        .create(CreateCategoryInput {
            name: "Categoría de prueba".to_string(),
            parent_id: None,
        })
        .await
        .expect("crear categoría");
    let created = h
        .writer
        .create(CreatePromptInput {
            title: Some("Con categoría".to_string()),
            body: "Contenido de la única versión".to_string(),
            tags: vec![],
            category_id: Some(category.id.clone()),
            source: CaptureSource::Editor,
        })
        .await
        .expect("crear prompt");
    let id = IdString(created.id.to_string());

    // Simula que la categoría desaparece después de que la transacción leyó
    // su id, pero antes de leer su nombre para reindexar FTS. La FK limpia
    // `prompt.category_id`, pero el snapshot en memoria aún tiene el id viejo.
    let category_id: i64 = category
        .id
        .0
        .parse()
        .expect("el id de categoría debe ser numérico");
    sqlx::query(&format!(
        "CREATE TRIGGER borrar_categoria_al_versionar
         AFTER INSERT ON prompt_version
         WHEN NEW.version_number > 1
         BEGIN
             DELETE FROM category WHERE id = {category_id};
         END"
    ))
    .execute(h.writer.db().pool())
    .await
    .expect("crear trigger de prueba");

    let error = h
        .writer
        .restore_version(RestoreVersionInput {
            prompt_id: id.clone(),
            version_number: IdString("1".to_string()),
        })
        .await
        .expect_err("la lectura fallida de la categoría no debe silenciarse");
    assert_eq!(error.code, "category.not_found");

    let detail = h.reader.get(&id).await.expect("leer detalle");
    assert_eq!(
        detail.current_version_number.0, "1",
        "la restauración fallida debe revertir la nueva versión"
    );
    assert_eq!(detail.versions.len(), 1);
    assert_eq!(
        h.categories.list().await.expect("listar categorías").len(),
        1,
        "el rollback también debe conservar la categoría que borró el trigger"
    );
}

#[tokio::test]
async fn trash_restore_delete_and_idempotent_usage_work_end_to_end() {
    let h = setup().await;

    let created = h
        .writer
        .create(CreatePromptInput {
            title: Some("Usable".to_string()),
            body: "Texto reutilizable".to_string(),
            tags: vec!["plantilla".to_string()],
            category_id: None,
            source: CaptureSource::Editor,
        })
        .await
        .expect("crear");
    let id = IdString(created.id.to_string());

    // Uso idempotente con mismo client_event_id solo suma 1.
    let after_first = h
        .writer
        .record_usage(RecordUsageInput {
            prompt_id: id.clone(),
            client_event_id: "evt-1".to_string(),
            kind: UsageKind::Copy,
        })
        .await
        .expect("primer uso");
    assert_eq!(after_first.use_count, 1);

    let after_dup = h
        .writer
        .record_usage(RecordUsageInput {
            prompt_id: id.clone(),
            client_event_id: "evt-1".to_string(),
            kind: UsageKind::Copy,
        })
        .await
        .expect("uso duplicado");
    assert_eq!(after_dup.use_count, 1);

    // Enviar a papelera oculta de búsqueda; restaurar devuelve a búsqueda.
    h.writer.trash(&id).await.expect("papelera");
    let in_trash = h
        .search
        .search(SearchQuery {
            text: Some("reutilizable".to_string()),
            limit: None,
            offset: None,
        })
        .await
        .expect("buscar en papelera");
    assert!(in_trash.items.is_empty());

    h.writer.restore(&id).await.expect("restaurar");
    let restored = h
        .search
        .search(SearchQuery {
            text: Some("reutilizable".to_string()),
            limit: None,
            offset: None,
        })
        .await
        .expect("buscar restaurado");
    assert_eq!(restored.items.len(), 1);

    // Borrado permanente limpia prompt, FTS y decrementa tag.
    h.writer
        .delete_permanently(&id)
        .await
        .expect("borrar permanente");
    let after_delete = h.reader.get(&id).await;
    assert!(after_delete.is_err());

    let tag_count: i64 = sqlx::query_scalar("SELECT usage_count FROM tag WHERE name = 'plantilla'")
        .fetch_one(h.writer.db().pool())
        .await
        .expect("usage_count tras borrar");
    assert_eq!(tag_count, 0);
}
