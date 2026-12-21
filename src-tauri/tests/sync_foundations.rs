//! Tests de integración de los fundamentos de sincronización local (D-42).
//!
//! Verifican que la outbox se escribe en la MISMA transacción que el cambio de
//! dominio, que cada mutación incrementa `rev` y encola el snapshot esperado,
//! y que el estado local de sincronización se gestiona sin red.

use std::sync::Arc;

use promptvault_lib::dto::{
    CaptureSource, CreateCategoryInput, CreatePromptInput, IdString, RecordUsageInput,
    RestoreVersionInput, UpdatePromptInput, UsageKind,
};
use promptvault_lib::infrastructure::clock::SystemClock;
use promptvault_lib::infrastructure::db::Database;
use promptvault_lib::infrastructure::migrator;
use promptvault_lib::repositories::sqlite::SqliteOutboxRepo;
use promptvault_lib::repositories::{OutboxOp, OutboxRepo};
use promptvault_lib::services::{CategoryService, PromptWriter, SyncService, VaultIoService};

struct Harness {
    db: Database,
    writer: PromptWriter,
    categories: CategoryService,
    vault: VaultIoService,
    sync: SyncService,
    _dir: tempfile::TempDir,
}

async fn setup() -> Harness {
    let dir = tempfile::TempDir::new().expect("crear directorio temporal");
    let db_path = dir.path().join("sync.db");
    let db = Database::open(&db_path).await.expect("abrir base");
    migrator::ensure_schema(db.pool(), &db_path, &SystemClock)
        .await
        .expect("migrar base");

    let clock = Arc::new(SystemClock);
    Harness {
        writer: PromptWriter::new(db.clone(), clock.clone()),
        categories: CategoryService::new(db.clone(), clock.clone()),
        vault: VaultIoService::new(db.clone(), clock),
        sync: SyncService::new(db.clone()),
        db,
        _dir: dir,
    }
}

fn json_of(op: &OutboxOp) -> serde_json::Value {
    serde_json::from_str(&op.payload).expect("payload JSON válido")
}

fn ids_of_type(ops: &[OutboxOp], entity_type: &str) -> Vec<OutboxOp> {
    ops.iter()
        .filter(|op| op.entity_type == entity_type)
        .cloned()
        .collect()
}

async fn clear_outbox(h: &Harness) {
    sqlx::query("DELETE FROM outbox")
        .execute(h.db.pool())
        .await
        .expect("limpiar outbox de prueba");
}

fn prompt_input(
    title: &str,
    body: &str,
    tags: &[&str],
    category_id: Option<String>,
) -> CreatePromptInput {
    CreatePromptInput {
        title: Some(title.to_string()),
        body: body.to_string(),
        tags: tags.iter().map(|tag| (*tag).to_string()).collect(),
        category_id: category_id.map(IdString),
        source: CaptureSource::Editor,
    }
}

#[tokio::test]
async fn categoria_encola_payload_camel_case_con_padre_y_ruta() {
    let h = setup().await;

    let root = h
        .categories
        .create(CreateCategoryInput {
            name: "Ingeniería".to_string(),
            parent_id: None,
        })
        .await
        .expect("crear raíz");
    let child = h
        .categories
        .create(CreateCategoryInput {
            name: "Revisión".to_string(),
            parent_id: Some(root.id.clone()),
        })
        .await
        .expect("crear hija");

    let ops = h.sync.pending(100).await.expect("leer outbox");
    assert_eq!(ops.len(), 2, "una operación por categoría creada");

    let root_id: i64 = root.id.0.parse().expect("id de raíz");
    let root_sync: String = sqlx::query_scalar("SELECT sync_id FROM category WHERE id = ?1")
        .bind(root_id)
        .fetch_one(h.db.pool())
        .await
        .expect("sync_id de raíz");

    let root_op = &ops[0];
    assert_eq!(root_op.entity_type, "category");
    assert_eq!(root_op.entity_sync_id, root_sync);
    assert_eq!(root_op.rev, 1);
    assert_eq!(root_op.deleted_at, None);
    assert_eq!(root_op.state, "pending");
    let payload = json_of(root_op);
    assert_eq!(payload["name"], "Ingeniería");
    assert_eq!(payload["slug"], "ingenieria");
    assert!(payload["parentSyncId"].is_null());
    assert_eq!(payload["path"], format!("/{root_id}/"));
    assert_eq!(payload["sortOrder"], 0);
    assert_eq!(payload["createdAt"], payload["updatedAt"]);

    let child_op = &ops[1];
    let child_payload = json_of(child_op);
    assert_eq!(child_payload["name"], "Revisión");
    assert_eq!(child_payload["parentSyncId"], root_sync);
    let child_id: i64 = child.id.0.parse().expect("id de hija");
    assert_eq!(child_payload["path"], format!("/{root_id}/{child_id}/"));
    assert_eq!(child_op.rev, 1);
}

#[tokio::test]
async fn crear_prompt_encola_prompt_version_tags_y_relaciones() {
    let h = setup().await;
    let category = h
        .categories
        .create(CreateCategoryInput {
            name: "Escritura".to_string(),
            parent_id: None,
        })
        .await
        .expect("crear categoría");
    let category_id: i64 = category.id.0.parse().expect("id de categoría");
    let category_sync_id: String = sqlx::query_scalar("SELECT sync_id FROM category WHERE id = ?1")
        .bind(category_id)
        .fetch_one(h.db.pool())
        .await
        .expect("sync_id de categoría");

    clear_outbox(&h).await;
    let body = "Responde de forma clara y directa.";
    let prompt = h
        .writer
        .create(prompt_input(
            "Respuesta directa",
            body,
            &["Rust", "SQL"],
            Some(category.id.0.clone()),
        ))
        .await
        .expect("crear prompt");

    let prompt_sync_id: String = sqlx::query_scalar("SELECT sync_id FROM prompt WHERE id = ?1")
        .bind(prompt.id)
        .fetch_one(h.db.pool())
        .await
        .expect("sync_id de prompt");
    assert_eq!(prompt_sync_id.len(), 26, "sync_id es un ULID");

    let ops = h.sync.pending(100).await.expect("leer outbox");
    assert_eq!(ops.len(), 6, "prompt + versión + 2 tags + 2 enlaces");

    let prompt_ops = ids_of_type(&ops, "prompt");
    assert_eq!(prompt_ops.len(), 1);
    let prompt_op = &prompt_ops[0];
    assert_eq!(prompt_op.entity_sync_id, prompt_sync_id);
    assert_eq!(prompt_op.rev, 1);
    assert_eq!(prompt_op.deleted_at, None);
    let payload = json_of(prompt_op);
    assert_eq!(payload["title"], "Respuesta directa");
    assert_eq!(payload["body"], body);
    assert_eq!(payload["categorySyncId"], category_sync_id);
    assert_eq!(payload["tags"], serde_json::json!(["Rust", "SQL"]));
    assert_eq!(payload["isFavorite"], false);
    assert_eq!(payload["status"], "active");
    assert_eq!(payload["currentVersionNumber"], 1);
    assert_eq!(payload["createdAt"], payload["updatedAt"]);

    let version_ops = ids_of_type(&ops, "prompt_version");
    assert_eq!(version_ops.len(), 1);
    let version_op = &version_ops[0];
    assert_eq!(version_op.rev, 1);
    let version_payload = json_of(version_op);
    let version_db_sync: String = sqlx::query_scalar(
        "SELECT sync_id FROM prompt_version WHERE prompt_id = ?1 AND version_number = 1",
    )
    .bind(prompt.id)
    .fetch_one(h.db.pool())
    .await
    .expect("sync_id de versión");
    assert_eq!(version_op.entity_sync_id, version_db_sync);
    assert_eq!(version_payload["promptSyncId"], prompt_sync_id);
    assert_eq!(version_payload["versionNumber"], 1);
    assert_eq!(version_payload["title"], "Respuesta directa");
    assert_eq!(version_payload["body"], body);
    assert_eq!(version_payload["bodySize"], body.len() as i64);
    assert_eq!(version_payload["changeKind"], "initial");
    assert!(version_payload["editorNote"].is_null());

    let tag_ops = ids_of_type(&ops, "tag");
    assert_eq!(tag_ops.len(), 2);
    let mut tag_names: Vec<String> = tag_ops
        .iter()
        .map(|op| json_of(op)["name"].as_str().unwrap_or_default().to_string())
        .collect();
    tag_names.sort();
    assert_eq!(tag_names, vec!["Rust".to_string(), "SQL".to_string()]);
    for op in &tag_ops {
        assert_eq!(op.rev, 1);
        let payload = json_of(op);
        assert_eq!(payload["status"], "active");
        assert_eq!(payload["createdAt"], payload["updatedAt"]);
        let db_sync: Option<String> =
            sqlx::query_scalar("SELECT sync_id FROM tag WHERE sync_id = ?1")
                .bind(&op.entity_sync_id)
                .fetch_optional(h.db.pool())
                .await
                .expect("buscar tag");
        assert_eq!(db_sync.as_deref(), Some(op.entity_sync_id.as_str()));
    }

    let link_ops = ids_of_type(&ops, "prompt_tag");
    assert_eq!(link_ops.len(), 2);
    let tag_sync_ids: std::collections::HashSet<String> =
        tag_ops.iter().map(|op| op.entity_sync_id.clone()).collect();
    let linked_tag_ids: std::collections::HashSet<String> = link_ops
        .iter()
        .map(|op| {
            json_of(op)["tagSyncId"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    assert_eq!(linked_tag_ids, tag_sync_ids);
    for op in &link_ops {
        assert_eq!(op.rev, 1);
        assert_eq!(op.deleted_at, None);
        let payload = json_of(op);
        assert_eq!(payload["promptSyncId"], prompt_sync_id);
        assert!(payload["assignedAt"].is_string());
    }
}

#[tokio::test]
async fn editar_prompt_encola_delta_de_tags_y_tombstones_de_enlaces() {
    let h = setup().await;
    let prompt = h
        .writer
        .create(prompt_input(
            "Título v1",
            "Cuerpo v1",
            &["Alfa", "Beta"],
            None,
        ))
        .await
        .expect("crear prompt");

    let alfa_sync: String = sqlx::query_scalar("SELECT sync_id FROM tag WHERE name = 'Alfa'")
        .fetch_one(h.db.pool())
        .await
        .expect("sync_id de Alfa");
    let beta_sync: String = sqlx::query_scalar("SELECT sync_id FROM tag WHERE name = 'Beta'")
        .fetch_one(h.db.pool())
        .await
        .expect("sync_id de Beta");
    clear_outbox(&h).await;

    h.writer
        .update(UpdatePromptInput {
            id: IdString(prompt.id.to_string()),
            title: Some("Título v2".to_string()),
            body: "Cuerpo v2".to_string(),
            tags: vec!["Beta".to_string(), "Gamma".to_string()],
            category_id: None,
            editor_note: Some("Cambio de tags".to_string()),
        })
        .await
        .expect("editar prompt");

    let prompt_rev: i64 = sqlx::query_scalar("SELECT rev FROM prompt WHERE id = ?1")
        .bind(prompt.id)
        .fetch_one(h.db.pool())
        .await
        .expect("leer rev");
    assert_eq!(prompt_rev, 2);

    let ops = h.sync.pending(100).await.expect("leer outbox");
    assert_eq!(ops.len(), 5, "prompt + versión + tag nuevo + 2 enlaces");

    let prompt_op = &ids_of_type(&ops, "prompt")[0];
    assert_eq!(prompt_op.rev, 2);
    let payload = json_of(prompt_op);
    assert_eq!(payload["title"], "Título v2");
    assert_eq!(payload["body"], "Cuerpo v2");
    assert_eq!(payload["tags"], serde_json::json!(["Beta", "Gamma"]));

    let version_ops = ids_of_type(&ops, "prompt_version");
    assert_eq!(version_ops.len(), 1);
    let version_payload = json_of(&version_ops[0]);
    assert_eq!(version_payload["versionNumber"], 2);
    assert_eq!(version_payload["changeKind"], "edit");
    assert_eq!(version_payload["editorNote"], "Cambio de tags");

    let tag_ops = ids_of_type(&ops, "tag");
    assert_eq!(tag_ops.len(), 1, "solo el tag nuevo se encola");
    assert_eq!(json_of(&tag_ops[0])["name"], "Gamma");
    assert_eq!(tag_ops[0].rev, 1);

    let link_ops = ids_of_type(&ops, "prompt_tag");
    assert_eq!(link_ops.len(), 2);
    let added: Vec<&OutboxOp> = link_ops
        .iter()
        .filter(|op| op.deleted_at.is_none())
        .collect();
    let removed: Vec<&OutboxOp> = link_ops
        .iter()
        .filter(|op| op.deleted_at.is_some())
        .collect();
    assert_eq!(added.len(), 1);
    assert_eq!(removed.len(), 1);

    let gamma_sync: String = sqlx::query_scalar("SELECT sync_id FROM tag WHERE name = 'Gamma'")
        .fetch_one(h.db.pool())
        .await
        .expect("sync_id de Gamma");
    assert_eq!(json_of(added[0])["tagSyncId"], gamma_sync);
    assert_eq!(added[0].rev, 1);

    assert_eq!(json_of(removed[0])["tagSyncId"], alfa_sync);
    assert_eq!(removed[0].rev, 2, "tombstone = rev del enlace + 1");

    // Beta permanece enlazado: no genera operación de enlace.
    let beta_links: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM prompt_tag pt JOIN tag t ON t.id = pt.tag_id
         WHERE pt.prompt_id = ?1 AND pt.deleted_at IS NULL AND t.name = 'Beta'",
    )
    .bind(prompt.id)
    .fetch_one(h.db.pool())
    .await
    .expect("contar Beta");
    assert_eq!(beta_links, 1);
    assert!(
        link_ops
            .iter()
            .all(|op| json_of(op)["tagSyncId"] != serde_json::Value::String(beta_sync.clone())),
        "el enlace que no cambió no se encola"
    );
}

#[tokio::test]
async fn quitar_y_readir_tag_conserva_sync_id_y_revive_el_enlace() {
    let h = setup().await;
    let prompt = h
        .writer
        .create(prompt_input(
            "Reetiquetar",
            "Cuerpo",
            &["Alfa", "Beta"],
            None,
        ))
        .await
        .expect("crear prompt");
    let id = IdString(prompt.id.to_string());
    let link_sync: String = sqlx::query_scalar(
        "SELECT pt.sync_id
         FROM prompt_tag pt
         JOIN tag t ON t.id = pt.tag_id
         WHERE pt.prompt_id = ?1 AND t.name = 'Alfa'",
    )
    .bind(prompt.id)
    .fetch_one(h.db.pool())
    .await
    .expect("sync_id del enlace a Alfa");

    clear_outbox(&h).await;
    h.writer
        .update(UpdatePromptInput {
            id: id.clone(),
            title: Some("Reetiquetar".to_string()),
            body: "Cuerpo".to_string(),
            tags: vec!["Beta".to_string()],
            category_id: None,
            editor_note: None,
        })
        .await
        .expect("quitar Alfa");

    let ops = h.sync.pending(100).await.expect("outbox tras quitar");
    let link_ops = ids_of_type(&ops, "prompt_tag");
    assert_eq!(link_ops.len(), 1, "solo el enlace retirado se encola");
    assert_eq!(link_ops[0].entity_sync_id, link_sync);
    assert_eq!(link_ops[0].rev, 2, "rev 1 + 1 al retirar");
    assert!(link_ops[0].deleted_at.is_some(), "tombstone del enlace");
    let (rev, deleted): (i64, Option<String>) =
        sqlx::query_as("SELECT rev, deleted_at FROM prompt_tag WHERE sync_id = ?1")
            .bind(&link_sync)
            .fetch_one(h.db.pool())
            .await
            .expect("enlace en papelera local");
    assert_eq!(rev, 2);
    assert!(deleted.is_some(), "el enlace no se borra físicamente");

    clear_outbox(&h).await;
    h.writer
        .update(UpdatePromptInput {
            id,
            title: Some("Reetiquetar".to_string()),
            body: "Cuerpo".to_string(),
            tags: vec!["Beta".to_string(), "Alfa".to_string()],
            category_id: None,
            editor_note: None,
        })
        .await
        .expect("re-añadir Alfa");

    let ops = h.sync.pending(100).await.expect("outbox tras re-añadir");
    let link_ops = ids_of_type(&ops, "prompt_tag");
    assert_eq!(link_ops.len(), 1, "solo el enlace reactivado se encola");
    assert_eq!(
        link_ops[0].entity_sync_id, link_sync,
        "re-añadir conserva la identidad global del enlace"
    );
    assert_eq!(link_ops[0].rev, 3, "rev 2 + 1 al reactivar");
    assert_eq!(link_ops[0].deleted_at, None);
    assert!(json_of(&link_ops[0])["assignedAt"].is_string());
    let prompt_payload = json_of(&ids_of_type(&ops, "prompt")[0]);
    assert_eq!(prompt_payload["tags"], serde_json::json!(["Alfa", "Beta"]));

    let prompt_links: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM prompt_tag WHERE prompt_id = ?1")
            .bind(prompt.id)
            .fetch_one(h.db.pool())
            .await
            .expect("contar enlaces del prompt");
    assert_eq!(prompt_links, 2, "sin filas duplicadas por tag");
    let (rev, deleted, assigned_at): (i64, Option<String>, String) =
        sqlx::query_as("SELECT rev, deleted_at, assigned_at FROM prompt_tag WHERE sync_id = ?1")
            .bind(&link_sync)
            .fetch_one(h.db.pool())
            .await
            .expect("enlace reactivado");
    assert_eq!(rev, 3);
    assert_eq!(deleted, None);
    assert_eq!(json_of(&link_ops[0])["assignedAt"], assigned_at.as_str());

    let exported = h.vault.export_vault().await.expect("exportar");
    assert_eq!(
        exported.prompts[0].tags,
        vec!["Alfa".to_string(), "Beta".to_string()],
        "la exportación ignora enlaces en papelera"
    );
}

#[tokio::test]
async fn ciclo_de_vida_incrementa_rev_y_encola_cada_cambio() {
    let h = setup().await;
    let prompt = h
        .writer
        .create(prompt_input("Versión 1", "Cuerpo original", &[], None))
        .await
        .expect("crear prompt");
    let id = IdString(prompt.id.to_string());

    h.writer
        .update(UpdatePromptInput {
            id: id.clone(),
            title: Some("Versión 2".to_string()),
            body: "Cuerpo editado".to_string(),
            tags: vec![],
            category_id: None,
            editor_note: None,
        })
        .await
        .expect("crear v2");

    clear_outbox(&h).await;
    h.writer
        .restore_version(RestoreVersionInput {
            prompt_id: id.clone(),
            version_number: IdString("1".to_string()),
        })
        .await
        .expect("restaurar v1");

    let ops = h.sync.pending(100).await.expect("leer outbox");
    assert_eq!(ops.len(), 2);
    let prompt_op = &ids_of_type(&ops, "prompt")[0];
    assert_eq!(prompt_op.rev, 3);
    let prompt_payload = json_of(prompt_op);
    assert_eq!(prompt_payload["title"], "Versión 1");
    assert_eq!(prompt_payload["body"], "Cuerpo original");
    assert_eq!(prompt_payload["currentVersionNumber"], 3);
    let version_op = &ids_of_type(&ops, "prompt_version")[0];
    let version_payload = json_of(version_op);
    assert_eq!(version_payload["versionNumber"], 3);
    assert_eq!(version_payload["changeKind"], "restore");
    assert_eq!(version_payload["editorNote"], "Restaurada desde v1");

    clear_outbox(&h).await;
    h.writer
        .toggle_favorite(&id)
        .await
        .expect("marcar favorito");
    let ops = h.sync.pending(100).await.expect("outbox tras favorito");
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0].rev, 4);
    assert_eq!(json_of(&ops[0])["isFavorite"], true);

    clear_outbox(&h).await;
    h.writer.trash(&id).await.expect("enviar a papelera");
    let ops = h.sync.pending(100).await.expect("outbox tras papelera");
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0].rev, 5);
    assert_eq!(json_of(&ops[0])["status"], "trashed");
    assert_eq!(ops[0].deleted_at, None);

    clear_outbox(&h).await;
    h.writer.restore(&id).await.expect("restaurar de papelera");
    let ops = h.sync.pending(100).await.expect("outbox tras restaurar");
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0].rev, 6);
    assert_eq!(json_of(&ops[0])["status"], "active");

    let final_rev: i64 = sqlx::query_scalar("SELECT rev FROM prompt WHERE id = ?1")
        .bind(prompt.id)
        .fetch_one(h.db.pool())
        .await
        .expect("leer rev final");
    assert_eq!(final_rev, 6);
}

#[tokio::test]
async fn borrado_definitivo_encola_tombstones_y_limpia_lo_local() {
    let h = setup().await;
    let prompt = h
        .writer
        .create(prompt_input("Borrar", "Cuerpo", &["Alfa", "Beta"], None))
        .await
        .expect("crear prompt");
    let id = IdString(prompt.id.to_string());
    h.writer
        .update(UpdatePromptInput {
            id: id.clone(),
            title: Some("Borrar v2".to_string()),
            body: "Cuerpo v2".to_string(),
            tags: vec!["Beta".to_string(), "Gamma".to_string()],
            category_id: None,
            editor_note: None,
        })
        .await
        .expect("editar");

    let prompt_sync: String = sqlx::query_scalar("SELECT sync_id FROM prompt WHERE id = ?1")
        .bind(prompt.id)
        .fetch_one(h.db.pool())
        .await
        .expect("sync_id de prompt");
    let version_syncs: Vec<String> = sqlx::query_scalar(
        "SELECT sync_id FROM prompt_version WHERE prompt_id = ?1 ORDER BY version_number",
    )
    .bind(prompt.id)
    .fetch_all(h.db.pool())
    .await
    .expect("sync_ids de versiones");
    assert_eq!(version_syncs.len(), 2);
    let active_tag_syncs: Vec<String> = sqlx::query_scalar(
        "SELECT t.sync_id FROM prompt_tag pt JOIN tag t ON t.id = pt.tag_id
         WHERE pt.prompt_id = ?1 AND pt.deleted_at IS NULL ORDER BY t.name",
    )
    .bind(prompt.id)
    .fetch_all(h.db.pool())
    .await
    .expect("sync_ids de tags activos");
    assert_eq!(active_tag_syncs.len(), 2);

    clear_outbox(&h).await;
    h.writer.delete_permanently(&id).await.expect("borrar");

    let ops = h.sync.pending(100).await.expect("leer outbox");
    assert_eq!(ops.len(), 5, "prompt + 2 versiones + 2 enlaces");
    assert!(ops.iter().all(|op| op.deleted_at.is_some()));

    let prompt_ops = ids_of_type(&ops, "prompt");
    assert_eq!(prompt_ops.len(), 1);
    assert_eq!(prompt_ops[0].rev, 3, "rev local (2) + 1");
    assert_eq!(prompt_ops[0].entity_sync_id, prompt_sync);
    assert_eq!(json_of(&prompt_ops[0]), serde_json::json!({}));

    let version_ops = ids_of_type(&ops, "prompt_version");
    assert_eq!(version_ops.len(), 2);
    let dead_version_ids: std::collections::HashSet<String> = version_ops
        .iter()
        .map(|op| op.entity_sync_id.clone())
        .collect();
    let expected_versions: std::collections::HashSet<String> =
        version_syncs.iter().cloned().collect();
    assert_eq!(dead_version_ids, expected_versions);
    for op in &version_ops {
        assert_eq!(op.rev, 2, "versión rev 1 + 1");
        assert_eq!(json_of(op), serde_json::json!({}));
    }

    let link_ops = ids_of_type(&ops, "prompt_tag");
    assert_eq!(link_ops.len(), 2);
    let dead_tag_ids: std::collections::HashSet<String> = link_ops
        .iter()
        .map(|op| {
            json_of(op)["tagSyncId"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    let expected_tags: std::collections::HashSet<String> = active_tag_syncs.into_iter().collect();
    assert_eq!(dead_tag_ids, expected_tags);
    for op in &link_ops {
        assert_eq!(op.rev, 2);
        assert_eq!(json_of(op)["promptSyncId"], prompt_sync);
    }

    let remaining_prompts: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM prompt")
        .fetch_one(h.db.pool())
        .await
        .expect("contar prompts");
    let remaining_versions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM prompt_version")
        .fetch_one(h.db.pool())
        .await
        .expect("contar versiones");
    let remaining_links: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM prompt_tag")
        .fetch_one(h.db.pool())
        .await
        .expect("contar enlaces");
    assert_eq!(
        (remaining_prompts, remaining_versions, remaining_links),
        (0, 0, 0),
        "el borrado físico local se conserva, la outbox sobrevive"
    );
}

#[tokio::test]
async fn reactivar_tag_en_papelera_incrementa_rev_y_encola_el_tag() {
    let h = setup().await;
    h.writer
        .create(prompt_input("Primero", "Cuerpo", &["Archivado"], None))
        .await
        .expect("crear primero");
    let original_sync: String =
        sqlx::query_scalar("SELECT sync_id FROM tag WHERE name = 'Archivado'")
            .fetch_one(h.db.pool())
            .await
            .expect("sync_id original");
    sqlx::query("UPDATE tag SET status = 'trashed' WHERE name = 'Archivado'")
        .execute(h.db.pool())
        .await
        .expect("simular tag en papelera");
    clear_outbox(&h).await;

    h.writer
        .create(prompt_input("Segundo", "Cuerpo", &["archivado"], None))
        .await
        .expect("crear segundo");

    let ops = h.sync.pending(100).await.expect("leer outbox");
    let tag_ops = ids_of_type(&ops, "tag");
    assert_eq!(tag_ops.len(), 1, "el tag reactivado se encola una vez");
    assert_eq!(tag_ops[0].entity_sync_id, original_sync);
    assert_eq!(tag_ops[0].rev, 2, "rev 1 + 1 al reactivar");
    assert_eq!(tag_ops[0].deleted_at, None);
    let payload = json_of(&tag_ops[0]);
    assert_eq!(payload["name"], "Archivado");
    assert_eq!(payload["status"], "active");
    let (created_at, updated_at): (String, String) =
        sqlx::query_as("SELECT created_at, updated_at FROM tag")
            .fetch_one(h.db.pool())
            .await
            .expect("leer timestamps del tag");
    assert_eq!(payload["createdAt"], created_at.as_str());
    assert_eq!(payload["updatedAt"], updated_at.as_str());
    assert!(
        updated_at > created_at,
        "reactivar actualiza updated_at sin cambiar createdAt"
    );

    let tag_rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tag")
        .fetch_one(h.db.pool())
        .await
        .expect("contar tags");
    assert_eq!(tag_rows, 1, "no se duplicó el tag");
    let (status, rev, usage): (String, i64, i64) =
        sqlx::query_as("SELECT status, rev, usage_count FROM tag")
            .fetch_one(h.db.pool())
            .await
            .expect("leer tag");
    assert_eq!((status.as_str(), rev, usage), ("active", 2, 2));
    assert_eq!(ids_of_type(&ops, "prompt_tag").len(), 1);
}

#[tokio::test]
async fn registrar_uso_no_encola_operaciones_ni_incrementa_rev() {
    let h = setup().await;
    let prompt = h
        .writer
        .create(prompt_input("Uso local", "Cuerpo", &[], None))
        .await
        .expect("crear");
    clear_outbox(&h).await;

    for _ in 0..2 {
        h.writer
            .record_usage(RecordUsageInput {
                prompt_id: IdString(prompt.id.to_string()),
                client_event_id: "evento-1".to_string(),
                kind: UsageKind::Copy,
            })
            .await
            .expect("registrar uso");
    }

    let ops = h.sync.pending(100).await.expect("leer outbox");
    assert!(ops.is_empty(), "el uso es local-only y no se encola");
    let (rev, use_count): (i64, i64) =
        sqlx::query_as("SELECT rev, use_count FROM prompt WHERE id = ?1")
            .bind(prompt.id)
            .fetch_one(h.db.pool())
            .await
            .expect("leer prompt");
    assert_eq!((rev, use_count), (1, 1), "idempotente y sin bump de rev");
}

#[tokio::test]
async fn fallo_de_transaccion_no_deja_operaciones_en_outbox() {
    let h = setup().await;
    let outcome = h
        .writer
        .create(prompt_input(
            "Huérfano",
            "No debe persistir",
            &["Tag"],
            Some("9999".to_string()),
        ))
        .await;
    assert!(outcome.is_err(), "categoría inexistente aborta la tx");

    let pending = h.sync.status().await.expect("estado").pending_ops;
    assert_eq!(pending, 0, "no quedó outbox de una tx revertida");
    let outbox_rows = h.sync.pending(100).await.expect("outbox");
    assert!(outbox_rows.is_empty());
    let direct = SqliteOutboxRepo
        .count_pending(h.db.pool())
        .await
        .expect("contar outbox");
    assert_eq!(direct, 0);
}

#[tokio::test]
async fn sync_service_gestiona_pendientes_fallos_cursor_y_estado() {
    let h = setup().await;
    h.writer
        .create(prompt_input("Sync", "Cuerpo", &["Tag"], None))
        .await
        .expect("crear prompt");

    let status = h.sync.status().await.expect("estado inicial");
    assert_eq!(status.pending_ops, 4, "prompt + versión + tag + enlace");
    assert_eq!(status.device_id.len(), 26);
    assert_eq!(status.cursor, None);
    assert_eq!(status.last_sync_at, None);
    assert_eq!(status.last_error, None);

    let all = h.sync.pending(100).await.expect("pendientes");
    assert_eq!(all.len(), 4);
    let first_page = h.sync.pending(2).await.expect("primera página");
    assert_eq!(first_page.len(), 2);
    assert_eq!(first_page[0].op_id, all[0].op_id);
    assert_eq!(first_page[1].op_id, all[1].op_id);

    let first_id = all[0].op_id.clone();
    assert!(h
        .sync
        .mark_failed(&first_id, "sin red", "2026-12-21T10:00:00Z")
        .await
        .expect("marcar fallido"));
    assert!(!h
        .sync
        .mark_failed("op-inexistente", "x", "2026-12-21T10:00:01Z")
        .await
        .expect("marcar inexistente"));
    let (state, attempts, last_error): (String, i64, Option<String>) =
        sqlx::query_as("SELECT state, attempt_count, last_error FROM outbox WHERE op_id = ?1")
            .bind(&first_id)
            .fetch_one(h.db.pool())
            .await
            .expect("leer op fallida");
    assert_eq!(state, "failed");
    assert_eq!(attempts, 1);
    assert_eq!(last_error.as_deref(), Some("sin red"));
    assert_eq!(
        h.sync.status().await.expect("estado").pending_ops,
        4,
        "una op fallida sigue pendiente de reintento"
    );

    let synced_ids = vec![all[0].op_id.clone(), all[1].op_id.clone()];
    let marked = h
        .sync
        .mark_synced(&synced_ids, "2026-12-21T10:01:00Z")
        .await
        .expect("marcar sincronizadas");
    assert_eq!(marked, 2);
    let marked_again = h
        .sync
        .mark_synced(&synced_ids, "2026-12-21T10:02:00Z")
        .await
        .expect("remarcar");
    assert_eq!(marked_again, 0, "marcar de nuevo no escribe filas");

    h.sync
        .set_error(Some("servidor no disponible"))
        .await
        .expect("guardar error");
    let status = h.sync.status().await.expect("estado con error");
    assert_eq!(status.last_error.as_deref(), Some("servidor no disponible"));
    assert_eq!(status.pending_ops, 2);

    h.sync
        .set_cursor(Some("cursor-42"), "2026-12-21T10:03:00Z")
        .await
        .expect("avanzar cursor");
    let status = h.sync.status().await.expect("estado con cursor");
    assert_eq!(status.cursor.as_deref(), Some("cursor-42"));
    assert_eq!(status.last_sync_at.as_deref(), Some("2026-12-21T10:03:00Z"));
    assert_eq!(status.last_error, None, "un pull exitoso limpia el error");

    let rest: Vec<String> = h
        .sync
        .pending(100)
        .await
        .expect("restantes")
        .into_iter()
        .map(|op| op.op_id)
        .collect();
    assert_eq!(rest.len(), 2);
    assert_eq!(
        h.sync
            .mark_synced(&rest, "2026-12-21T10:04:00Z")
            .await
            .expect("sincronizar restantes"),
        2
    );
    assert_eq!(h.sync.status().await.expect("estado final").pending_ops, 0);
    assert!(h.sync.pending(100).await.expect("outbox final").is_empty());
}

#[tokio::test]
async fn importar_boveda_encola_entidades_creadas_y_respeta_padres() {
    let source = setup().await;
    let root = source
        .categories
        .create(CreateCategoryInput {
            name: "Ingeniería".to_string(),
            parent_id: None,
        })
        .await
        .expect("raíz origen");
    let child = source
        .categories
        .create(CreateCategoryInput {
            name: "Revisión".to_string(),
            parent_id: Some(root.id),
        })
        .await
        .expect("hija origen");
    let prompt = source
        .writer
        .create(prompt_input(
            "Checklist",
            "Cuerpo v1",
            &["review", "calidad"],
            Some(child.id.0.clone()),
        ))
        .await
        .expect("prompt origen");
    source
        .writer
        .update(UpdatePromptInput {
            id: IdString(prompt.id.to_string()),
            title: Some("Checklist v2".to_string()),
            body: "Cuerpo v2".to_string(),
            tags: vec!["review".to_string(), "seguridad".to_string()],
            category_id: Some(child.id.clone()),
            editor_note: None,
        })
        .await
        .expect("editar origen");
    source
        .writer
        .toggle_favorite(&IdString(prompt.id.to_string()))
        .await
        .expect("favorito origen");
    let exported = source.vault.export_vault().await.expect("exportar");

    let dest = setup().await;
    assert_eq!(
        dest.sync
            .status()
            .await
            .expect("estado destino")
            .pending_ops,
        0
    );
    let summary = dest
        .vault
        .import_vault(exported.clone())
        .await
        .expect("importar");
    assert_eq!(summary.categories_created.0, "2");
    assert_eq!(summary.prompts_imported.0, "1");

    let ops = dest.sync.pending(100).await.expect("outbox destino");
    assert_eq!(
        ids_of_type(&ops, "category").len(),
        2,
        "dos categorías nuevas"
    );
    assert_eq!(ids_of_type(&ops, "prompt").len(), 1);
    assert_eq!(ids_of_type(&ops, "prompt_version").len(), 2);
    assert_eq!(
        ids_of_type(&ops, "tag").len(),
        2,
        "solo los tags vigentes del prompt"
    );
    assert_eq!(ids_of_type(&ops, "prompt_tag").len(), 2);
    assert_eq!(ops.len(), 9);
    for op in &ops {
        assert_eq!(op.rev, 1);
        assert_eq!(op.deleted_at, None);
        json_of(op);
    }

    let category_ops = ids_of_type(&ops, "category");
    let root_op = category_ops
        .iter()
        .find(|op| json_of(op)["name"] == "Ingeniería")
        .expect("op de raíz");
    let child_op = category_ops
        .iter()
        .find(|op| json_of(op)["name"] == "Revisión")
        .expect("op de hija");
    assert!(json_of(root_op)["parentSyncId"].is_null());
    assert_eq!(json_of(child_op)["parentSyncId"], root_op.entity_sync_id);
    let prompt_payload = json_of(&ids_of_type(&ops, "prompt")[0]);
    assert_eq!(
        prompt_payload["categorySyncId"], child_op.entity_sync_id,
        "la categoría importada se enlaza por sync_id"
    );
    assert_eq!(prompt_payload["isFavorite"], true);
    assert_eq!(
        prompt_payload["tags"],
        serde_json::json!(["review", "seguridad"])
    );

    // Reimportar no crea entidades ni operaciones nuevas.
    let second = dest.vault.import_vault(exported).await.expect("reimportar");
    assert_eq!(second.prompts_skipped.0, "1");
    assert_eq!(dest.sync.pending(100).await.expect("outbox").len(), 9);

    // Todo lo persistido localmente tiene ULID único y no nulo.
    for table in ["category", "prompt", "prompt_version", "tag", "prompt_tag"] {
        let sql =
            format!("SELECT COUNT(*) FROM {table} WHERE sync_id IS NULL OR LENGTH(sync_id) != 26");
        let invalid: i64 = sqlx::query_scalar(&sql)
            .fetch_one(dest.db.pool())
            .await
            .expect("validar sync_id");
        assert_eq!(invalid, 0, "sync_id inválido en {table}");
    }
}
