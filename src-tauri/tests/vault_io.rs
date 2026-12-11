//! Tests de integración de exportación e importación JSON (H-10).
//!
//! Verifica ida y vuelta completa (categorías jerárquicas, tags, historial de
//! versiones, favoritos, conteo de uso, FTS5) e idempotencia al reimportar.

use std::sync::Arc;

use promptvault_lib::dto::{
    CaptureSource, CreateCategoryInput, CreatePromptInput, IdString, RecordUsageInput, SearchQuery,
    UpdatePromptInput, UsageKind,
};
use promptvault_lib::infrastructure::clock::SystemClock;
use promptvault_lib::infrastructure::db::Database;
use promptvault_lib::infrastructure::migrator;
use promptvault_lib::services::{
    CategoryService, PromptReader, PromptWriter, SearchService, VaultIoService,
};

struct VaultHarness {
    writer: PromptWriter,
    reader: PromptReader,
    search: SearchService,
    categories: CategoryService,
    vault: VaultIoService,
    _dir: tempfile::TempDir,
}

async fn setup() -> VaultHarness {
    let dir = tempfile::TempDir::new().expect("crear directorio temporal");
    let db_path = dir.path().join("vault.db");
    let db = Database::open(&db_path).await.expect("abrir base");
    migrator::ensure_schema(db.pool(), &db_path, &SystemClock)
        .await
        .expect("migrar base");

    let clock = Arc::new(SystemClock);
    VaultHarness {
        writer: PromptWriter::new(db.clone(), clock.clone()),
        reader: PromptReader::new(db.clone()),
        search: SearchService::new(db.clone()),
        categories: CategoryService::new(db.clone(), clock.clone()),
        vault: VaultIoService::new(db, clock),
        _dir: dir,
    }
}

#[tokio::test]
async fn export_import_roundtrip_preserves_hierarchy_versions_and_is_idempotent() {
    let src = setup().await;

    let root = src
        .categories
        .create(CreateCategoryInput {
            name: "Ingeniería".to_string(),
            parent_id: None,
        })
        .await
        .expect("crear raíz");
    let child = src
        .categories
        .create(CreateCategoryInput {
            name: "Revisión".to_string(),
            parent_id: Some(root.id.clone()),
        })
        .await
        .expect("crear hija");

    let created = src
        .writer
        .create(CreatePromptInput {
            title: Some("Checklist PR".to_string()),
            body: "Revisa invariantes v1".to_string(),
            tags: vec!["review".to_string(), "calidad".to_string()],
            category_id: Some(child.id.clone()),
            source: CaptureSource::Editor,
        })
        .await
        .expect("crear prompt");
    let id = IdString(created.id.to_string());

    src.writer
        .update(UpdatePromptInput {
            id: id.clone(),
            title: Some("Checklist PR v2".to_string()),
            body: "Revisa invariantes y cobertura v2".to_string(),
            tags: vec!["review".to_string(), "seguridad".to_string()],
            category_id: Some(child.id.clone()),
            editor_note: Some("Añadida seguridad".to_string()),
        })
        .await
        .expect("editar prompt");
    src.writer.toggle_favorite(&id).await.expect("favorito");
    src.writer
        .record_usage(RecordUsageInput {
            prompt_id: id.clone(),
            client_event_id: "copy-1".to_string(),
            kind: UsageKind::Copy,
        })
        .await
        .expect("uso");

    let exported = src.vault.export_vault().await.expect("exportar");
    assert_eq!(exported.categories.len(), 2);
    assert_eq!(exported.prompts.len(), 1);
    assert_eq!(exported.prompts[0].versions.len(), 2);

    // Importar en una bóveda limpia.
    let dst = setup().await;
    let first = dst
        .vault
        .import_vault(exported.clone())
        .await
        .expect("importar");
    assert_eq!(first.categories_created.0, "2");
    assert_eq!(first.prompts_imported.0, "1");
    assert_eq!(first.prompts_skipped.0, "0");

    // Reimportar el mismo respaldo no duplica nada.
    let second = dst.vault.import_vault(exported).await.expect("reimportar");
    assert_eq!(second.categories_created.0, "0");
    assert_eq!(second.prompts_imported.0, "0");
    assert_eq!(second.prompts_skipped.0, "1");

    // FTS5 indexado y detalle con 2 versiones preservado.
    let hits = dst
        .search
        .search(SearchQuery {
            text: Some("cobertura".to_string()),
            limit: None,
            offset: None,
        })
        .await
        .expect("buscar importado");
    assert_eq!(hits.items.len(), 1);
    assert!(hits.items[0].is_favorite);
    assert_eq!(hits.items[0].use_count.0, "1");

    let detail = dst
        .reader
        .get(&hits.items[0].id)
        .await
        .expect("detalle importado");
    assert_eq!(detail.versions.len(), 2);
    assert_eq!(detail.tags, vec!["review", "seguridad"]);

    let dst_cats = dst.categories.list().await.expect("listar categorías");
    assert_eq!(dst_cats.len(), 2);
    assert_eq!(
        dst_cats[1].path,
        format!("/{}/{}/", dst_cats[0].id.0, dst_cats[1].id.0)
    );
}
