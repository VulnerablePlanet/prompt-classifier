//! Escritura y ciclo de vida de prompts (CU-01, RF-01, RF-06, RN-04, RN-12).
//!
//! Aplica las reglas RN-01, RN-04, RN-05, RN-06, RN-13 y la invariante D-14
//! (versión + denormalización + FTS en UNA transacción).

use std::sync::Arc;

use sqlx::{Row, Sqlite, Transaction};

use crate::domain::sync::{new_ulid, SyncEntityType};
use crate::domain::{errors, prompt::sanitize_prompt_body, prompt::Prompt, prompt::PromptStatus};
use crate::dto::{
    CaptureSource, CreatePromptInput, IdString, RecordUsageInput, RestoreVersionInput,
    UpdatePromptInput, UsageKind,
};
use crate::errors::AppError;
use crate::infrastructure::{clock::Clock, db::Database};
use crate::repositories::sqlite::{
    SqliteCategoryRepo, SqliteFtsIndex, SqliteOutboxRepo, SqlitePromptWriterRepo, SqliteTagRepo,
    SqliteVersionRepo,
};
use crate::repositories::{
    CategoryRepo, FtsIndex, FtsRecord, NewPromptRecord, NewVersionRecord, OutboxRepo,
    PromptRowRecord, PromptStatusUpdate, PromptTagLink, PromptWriterRepo, ResolvedTag,
    StorageError, TagRepo, TagSyncChanges, UpdatePromptRecord, UsageEventRecord, VersionRepo,
};
use crate::services::sync::{
    enqueue_payload, PromptSyncPayload, PromptTagSyncPayload, SyncOp, TagSyncPayload,
    VersionSyncPayload,
};

/// Caracteres del cuerpo que se denormalizan en `body_preview` (D-11).
pub const PREVIEW_CHARS: usize = 500;
/// Caracteres del título cuando el usuario no proporciona uno.
const DERIVED_TITLE_CHARS: usize = 80;
/// Heurística de tokens para español (aproximada; solo métrica, no facturación).
const CHARS_PER_TOKEN: i64 = 5;

#[derive(Clone)]
pub struct PromptWriter {
    db: Database,
    clock: Arc<dyn Clock>,
    prompts: Arc<dyn PromptWriterRepo>,
    versions: Arc<dyn VersionRepo>,
    fts: Arc<dyn FtsIndex>,
    tags: Arc<dyn TagRepo>,
    categories: Arc<dyn CategoryRepo>,
    outbox: Arc<dyn OutboxRepo>,
}

struct PreparedPrompt {
    title: String,
    body: String,
    preview: String,
    body_size: i64,
    token_estimate: i64,
    tags: Vec<String>,
}

impl PromptWriter {
    #[must_use]
    pub fn db(&self) -> &Database {
        &self.db
    }

    #[must_use]
    pub fn new(db: Database, clock: Arc<dyn Clock>) -> Self {
        Self {
            db,
            clock,
            prompts: Arc::new(SqlitePromptWriterRepo),
            versions: Arc::new(SqliteVersionRepo),
            fts: Arc::new(SqliteFtsIndex),
            tags: Arc::new(SqliteTagRepo),
            categories: Arc::new(SqliteCategoryRepo),
            outbox: Arc::new(SqliteOutboxRepo),
        }
    }

    /// Crea un prompt con su versión 1, su denormalización, sus tags y su
    /// indexación FTS, todo en una sola transacción (D-14).
    ///
    /// # Errors
    /// [`AppError`] de validación (RN-13, RN-09) o de almacenamiento si la
    /// transacción falla.
    pub async fn create(&self, input: CreatePromptInput) -> Result<Prompt, AppError> {
        self.create_with_note(input, None).await
    }

    /// Como [`Self::create`], con una nota en la versión 1 (p. ej. la atribución
    /// de un prompt importado de la comunidad).
    ///
    /// # Errors
    /// Los mismos que [`Self::create`].
    pub async fn create_with_note(
        &self,
        input: CreatePromptInput,
        editor_note: Option<String>,
    ) -> Result<Prompt, AppError> {
        let prepared = prepare_prompt(input.title.as_deref(), &input.body, &input.tags)?;

        // UNA transacción para todo (D-14). `BEGIN IMMEDIATE` evita BUSY_SNAPSHOT.
        let mut transaction = self.db.begin_write().await?;

        let uuid = uuid::Uuid::now_v7().to_string();
        let now = self.clock.now_iso();

        let category = resolve_category(
            &self.categories,
            &mut transaction,
            input.category_id.as_ref(),
        )
        .await?;
        let category_id = category.as_ref().map(|(id, _)| *id);

        let prompt_id = self
            .prompts
            .create_prompt(
                &mut transaction,
                &NewPromptRecord {
                    uuid: uuid.clone(),
                    sync_id: new_ulid(),
                    title: prepared.title.clone(),
                    preview: prepared.preview,
                    category_id,
                    created_at: now.clone(),
                },
            )
            .await?;

        let version = NewVersionRecord {
            prompt_id,
            sync_id: new_ulid(),
            version_number: 1, // RN-05
            title: prepared.title.clone(),
            body: prepared.body.clone(),
            body_size: prepared.body_size,
            token_estimate: prepared.token_estimate,
            change_kind: change_kind_for(input.source),
            editor_note,
            created_at: now.clone(),
        };
        self.versions
            .insert_version(&mut transaction, &version)
            .await?;

        // Resolución del vocabulario DENTRO de la tx (D-33).
        let resolved_tags = self
            .tags
            .resolve_tags(&mut transaction, &prepared.tags, &now)
            .await?;
        let tag_ids: Vec<i64> = resolved_tags.iter().map(|tag| tag.id).collect();
        let attached = self
            .tags
            .attach_tags(&mut transaction, prompt_id, &tag_ids, &now)
            .await?;

        let tags_csv = join_tag_names(&resolved_tags);
        self.fts
            .index_new_prompt(
                &mut transaction,
                FtsRecord {
                    prompt_id,
                    title: &prepared.title,
                    body: &prepared.body,
                    tags: &tags_csv,
                    category: category.as_ref().map_or("", |(_, name)| name.as_str()),
                },
            )
            .await?;

        // D-42: todo lo creado se encola en la misma transacción.
        let snapshot = self
            .enqueue_prompt_op(&mut transaction, prompt_id, Some(&version), &now)
            .await?;
        let tag_changes = TagSyncChanges {
            added: attached,
            removed: Vec::new(),
        };
        self.enqueue_tag_changes(
            &mut transaction,
            &snapshot.sync_id,
            &TagSyncContext {
                resolved: &resolved_tags,
                changes: &tag_changes,
                now: &now,
            },
        )
        .await?;

        transaction.commit().await?;

        Ok(Prompt {
            id: prompt_id,
            uuid,
            title: prepared.title,
            current_version_number: 1,
            status: PromptStatus::Active,
            is_favorite: false,
            use_count: 0,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    /// Edita un prompt existente creando una nueva versión inmutable (RN-04, RN-05).
    ///
    /// # Errors
    /// [`AppError`] `validation`, `not_found`, `conflict` (si está en papelera) o `storage`.
    pub async fn update(&self, input: UpdatePromptInput) -> Result<Prompt, AppError> {
        let prompt_id = parse_id(&input.id, "id")?;
        let prepared = prepare_prompt(input.title.as_deref(), &input.body, &input.tags)?;
        let editor_note = input
            .editor_note
            .as_deref()
            .map(str::trim)
            .filter(|note| !note.is_empty())
            .map(ToOwned::to_owned);

        let mut transaction = self.db.begin_write().await?;
        let now = self.clock.now_iso();

        let existing = require_active_prompt(&self.prompts, &mut transaction, prompt_id).await?;
        let next_version = existing.current_version_number + 1;

        let category = resolve_category(
            &self.categories,
            &mut transaction,
            input.category_id.as_ref(),
        )
        .await?;
        let category_id = category.as_ref().map(|(id, _)| *id);

        self.prompts
            .update_prompt(
                &mut transaction,
                &UpdatePromptRecord {
                    prompt_id,
                    title: &prepared.title,
                    preview: &prepared.preview,
                    category_id,
                    current_version_number: next_version,
                    updated_at: &now,
                },
            )
            .await?;

        let version = NewVersionRecord {
            prompt_id,
            sync_id: new_ulid(),
            version_number: next_version,
            title: prepared.title.clone(),
            body: prepared.body.clone(),
            body_size: prepared.body_size,
            token_estimate: prepared.token_estimate,
            change_kind: "edit",
            editor_note,
            created_at: now.clone(),
        };
        self.versions
            .insert_version(&mut transaction, &version)
            .await?;

        let resolved_tags = self
            .tags
            .resolve_tags(&mut transaction, &prepared.tags, &now)
            .await?;
        let tag_ids: Vec<i64> = resolved_tags.iter().map(|tag| tag.id).collect();
        let tag_changes = self
            .tags
            .replace_prompt_tags(&mut transaction, prompt_id, &tag_ids, &now)
            .await?;

        let tags_csv = join_tag_names(&resolved_tags);
        self.fts
            .reindex_prompt(
                &mut transaction,
                FtsRecord {
                    prompt_id,
                    title: &prepared.title,
                    body: &prepared.body,
                    tags: &tags_csv,
                    category: category.as_ref().map_or("", |(_, name)| name.as_str()),
                },
            )
            .await?;

        // D-42: prompt (rev incrementada), versión nueva, tags y relaciones.
        let snapshot = self
            .enqueue_prompt_op(&mut transaction, prompt_id, Some(&version), &now)
            .await?;
        self.enqueue_tag_changes(
            &mut transaction,
            &snapshot.sync_id,
            &TagSyncContext {
                resolved: &resolved_tags,
                changes: &tag_changes,
                now: &now,
            },
        )
        .await?;

        transaction.commit().await?;

        Ok(Prompt {
            id: existing.id,
            uuid: existing.uuid,
            title: prepared.title,
            current_version_number: next_version,
            status: PromptStatus::Active,
            is_favorite: existing.is_favorite,
            use_count: existing.use_count,
            created_at: existing.created_at,
            updated_at: now,
        })
    }

    /// Restaura una versión histórica creando una versión nueva (`change_kind = 'restore'`).
    ///
    /// # Errors
    /// [`AppError`] `not_found` si no existe el prompt o la versión, `conflict` si está en papelera.
    pub async fn restore_version(&self, input: RestoreVersionInput) -> Result<Prompt, AppError> {
        let prompt_id = parse_id(&input.prompt_id, "promptId")?;
        let target_version = parse_id(&input.version_number, "versionNumber")?;

        let mut transaction = self.db.begin_write().await?;
        let now = self.clock.now_iso();

        let existing = require_active_prompt(&self.prompts, &mut transaction, prompt_id).await?;
        let target = self
            .versions
            .find_version(&mut transaction, prompt_id, target_version)
            .await?
            .ok_or_else(|| {
                AppError::not_found(
                    "prompt.version.not_found",
                    format!("la versión {target_version} del prompt {prompt_id} no existe"),
                )
            })?;

        let next_version = existing.current_version_number + 1;
        let preview = preview_of(&target.body);

        self.prompts
            .update_prompt(
                &mut transaction,
                &UpdatePromptRecord {
                    prompt_id,
                    title: &target.title,
                    preview: &preview,
                    category_id: existing.category_id,
                    current_version_number: next_version,
                    updated_at: &now,
                },
            )
            .await?;

        let version = NewVersionRecord {
            prompt_id,
            sync_id: new_ulid(),
            version_number: next_version,
            title: target.title.clone(),
            body: target.body.clone(),
            body_size: target.body_size,
            token_estimate: target.token_estimate,
            change_kind: "restore",
            editor_note: Some(format!("Restaurada desde v{target_version}")),
            created_at: now.clone(),
        };
        self.versions
            .insert_version(&mut transaction, &version)
            .await?;

        // El nombre de la categoría alimenta el índice FTS: un fallo de lectura
        // debe revertir la restauración, no indexar una categoría vacía.
        let category_name = match existing.category_id {
            Some(cat_id) => load_category_name(&self.categories, &mut transaction, cat_id).await?,
            None => String::new(),
        };
        let tag_names = load_prompt_tag_names(&mut transaction, prompt_id).await?;
        let tags_csv = tag_names.join(", ");

        self.fts
            .reindex_prompt(
                &mut transaction,
                FtsRecord {
                    prompt_id,
                    title: &target.title,
                    body: &target.body,
                    tags: &tags_csv,
                    category: &category_name,
                },
            )
            .await?;

        self.enqueue_prompt_op(&mut transaction, prompt_id, Some(&version), &now)
            .await?;

        transaction.commit().await?;

        Ok(Prompt {
            id: existing.id,
            uuid: existing.uuid,
            title: target.title,
            current_version_number: next_version,
            status: PromptStatus::Active,
            is_favorite: existing.is_favorite,
            use_count: existing.use_count,
            created_at: existing.created_at,
            updated_at: now,
        })
    }

    /// Alterna el marcador de favorito.
    ///
    /// # Errors
    /// [`AppError`] `not_found` si no existe el prompt, o `storage`.
    pub async fn toggle_favorite(&self, id: &IdString) -> Result<Prompt, AppError> {
        let prompt_id = parse_id(id, "id")?;
        let mut transaction = self.db.begin_write().await?;
        let now = self.clock.now_iso();

        let row = self
            .prompts
            .toggle_favorite(&mut transaction, prompt_id, &now)
            .await?
            .ok_or_else(|| not_found_prompt(prompt_id))?;

        self.enqueue_prompt_op(&mut transaction, prompt_id, None, &now)
            .await?;

        transaction.commit().await?;
        Ok(row_to_prompt(row))
    }

    /// Envía el prompt a la papelera (`status = 'trashed'`).
    ///
    /// # Errors
    /// [`AppError`] `not_found` si no existe el prompt, o `storage`.
    pub async fn trash(&self, id: &IdString) -> Result<Prompt, AppError> {
        let prompt_id = parse_id(id, "id")?;
        let mut transaction = self.db.begin_write().await?;
        let now = self.clock.now_iso();

        let row = self
            .prompts
            .set_status(
                &mut transaction,
                &PromptStatusUpdate {
                    prompt_id,
                    status: "trashed",
                    trashed_at: Some(&now),
                    updated_at: &now,
                },
            )
            .await?
            .ok_or_else(|| not_found_prompt(prompt_id))?;

        self.enqueue_prompt_op(&mut transaction, prompt_id, None, &now)
            .await?;

        transaction.commit().await?;
        Ok(row_to_prompt(row))
    }

    /// Restaura un prompt desde la papelera (`status = 'active'`).
    ///
    /// # Errors
    /// [`AppError`] `not_found` si no existe el prompt, o `storage`.
    pub async fn restore(&self, id: &IdString) -> Result<Prompt, AppError> {
        let prompt_id = parse_id(id, "id")?;
        let mut transaction = self.db.begin_write().await?;
        let now = self.clock.now_iso();

        let row = self
            .prompts
            .set_status(
                &mut transaction,
                &PromptStatusUpdate {
                    prompt_id,
                    status: "active",
                    trashed_at: None,
                    updated_at: &now,
                },
            )
            .await?
            .ok_or_else(|| not_found_prompt(prompt_id))?;

        self.enqueue_prompt_op(&mut transaction, prompt_id, None, &now)
            .await?;

        transaction.commit().await?;
        Ok(row_to_prompt(row))
    }

    /// Elimina definitivamente el prompt, su historial FTS y ajusta `usage_count` de sus tags.
    ///
    /// # Errors
    /// [`AppError`] `not_found` si no existe el prompt, o `storage`.
    pub async fn delete_permanently(&self, id: &IdString) -> Result<(), AppError> {
        let prompt_id = parse_id(id, "id")?;
        let mut transaction = self.db.begin_write().await?;
        let now = self.clock.now_iso();

        let existing = self
            .prompts
            .find_prompt(&mut transaction, prompt_id)
            .await?
            .ok_or_else(|| not_found_prompt(prompt_id))?;

        // D-42: el borrado físico elimina en cascada versiones y relaciones
        // locales. Sus sync_id se leen y se encolan como tombstones antes del
        // DELETE, dentro de la misma transacción.
        let versions: Vec<(String, i64)> =
            sqlx::query_as("SELECT sync_id, rev FROM prompt_version WHERE prompt_id = ?1")
                .bind(prompt_id)
                .fetch_all(&mut *transaction)
                .await?;
        let links = load_prompt_tag_links(&mut transaction, prompt_id).await?;

        let tombstone = serde_json::json!({});
        enqueue_payload(
            &self.outbox,
            &mut transaction,
            &SyncOp {
                entity: SyncEntityType::Prompt,
                entity_sync_id: &existing.sync_id,
                rev: existing.rev + 1,
                deleted_at: Some(&now),
                now: &now,
            },
            &tombstone,
        )
        .await?;
        for (sync_id, rev) in &versions {
            enqueue_payload(
                &self.outbox,
                &mut transaction,
                &SyncOp {
                    entity: SyncEntityType::PromptVersion,
                    entity_sync_id: sync_id,
                    rev: rev + 1,
                    deleted_at: Some(&now),
                    now: &now,
                },
                &tombstone,
            )
            .await?;
        }
        enqueue_prompt_tag_tombstones(
            &self.outbox,
            &mut transaction,
            &existing.sync_id,
            &links,
            &now,
        )
        .await?;

        self.tags
            .decrement_usage_for_prompt(&mut transaction, prompt_id)
            .await?;
        self.fts.delete_prompt(&mut transaction, prompt_id).await?;
        let deleted = self
            .prompts
            .delete_prompt(&mut transaction, prompt_id)
            .await?;

        if !deleted {
            return Err(not_found_prompt(prompt_id));
        }

        transaction.commit().await?;
        Ok(())
    }

    /// Registra un uso (copiar, abrir, exportar) de forma idempotente (RN-12).
    ///
    /// # Errors
    /// [`AppError`] `validation`, `not_found` o `storage`.
    pub async fn record_usage(&self, input: RecordUsageInput) -> Result<Prompt, AppError> {
        let prompt_id = parse_id(&input.prompt_id, "promptId")?;
        let event_id = input.client_event_id.trim();
        if event_id.is_empty() {
            return Err(AppError::validation(
                "prompt.usage.empty_event",
                "el identificador del evento de uso no puede estar vacío",
                Some("clientEventId".to_string()),
            ));
        }

        let kind = match input.kind {
            UsageKind::Copy => "copy",
            UsageKind::Open => "open",
            UsageKind::Export => "export",
        };

        let mut transaction = self.db.begin_write().await?;
        let now = self.clock.now_iso();
        let row = self
            .prompts
            .record_usage(
                &mut transaction,
                &UsageEventRecord {
                    prompt_id,
                    client_event_id: event_id,
                    kind,
                    occurred_at: &now,
                },
            )
            .await?
            .ok_or_else(|| not_found_prompt(prompt_id))?;

        transaction.commit().await?;
        Ok(row_to_prompt(row))
    }

    /// Encola el snapshot del prompt y, si se creó una versión, también la
    /// versión inmutable (D-42). Devuelve el snapshot para reutilizarlo en las
    /// operaciones de tags/relaciones de la misma transacción.
    async fn enqueue_prompt_op(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        prompt_id: i64,
        version: Option<&NewVersionRecord>,
        now: &str,
    ) -> Result<PromptSyncSnapshot, StorageError> {
        let snapshot = load_prompt_sync_snapshot(transaction, prompt_id).await?;
        let payload = PromptSyncPayload {
            title: &snapshot.title,
            body: &snapshot.body,
            category_sync_id: snapshot.category_sync_id.as_deref(),
            tags: &snapshot.tags,
            is_favorite: snapshot.is_favorite,
            status: &snapshot.status,
            current_version_number: snapshot.current_version_number,
            created_at: &snapshot.created_at,
            updated_at: &snapshot.updated_at,
        };
        enqueue_payload(
            &self.outbox,
            transaction,
            &SyncOp {
                entity: SyncEntityType::Prompt,
                entity_sync_id: &snapshot.sync_id,
                rev: snapshot.rev,
                deleted_at: None,
                now,
            },
            &payload,
        )
        .await?;

        if let Some(record) = version {
            enqueue_version(&self.outbox, transaction, &snapshot.sync_id, record, now).await?;
        }
        Ok(snapshot)
    }

    /// Encola tags creados/reactivados y los enlaces `prompt_tag` añadidos o
    /// retirados por la resolución de tags (D-42).
    async fn enqueue_tag_changes(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        prompt_sync_id: &str,
        sync: &TagSyncContext<'_>,
    ) -> Result<(), StorageError> {
        let TagSyncContext {
            resolved,
            changes,
            now,
        } = *sync;
        for tag in resolved.iter().filter(|tag| tag.needs_sync()) {
            let payload = TagSyncPayload {
                name: &tag.name,
                slug: &tag.slug,
                color: None,
                status: "active",
                created_at: &tag.created_at,
                updated_at: &tag.updated_at,
            };
            enqueue_payload(
                &self.outbox,
                transaction,
                &SyncOp {
                    entity: SyncEntityType::Tag,
                    entity_sync_id: &tag.sync_id,
                    rev: tag.rev,
                    deleted_at: None,
                    now,
                },
                &payload,
            )
            .await?;
        }

        for link in &changes.added {
            let payload = PromptTagSyncPayload {
                prompt_sync_id,
                tag_sync_id: &link.tag_sync_id,
                assigned_at: &link.assigned_at,
            };
            enqueue_payload(
                &self.outbox,
                transaction,
                &SyncOp {
                    entity: SyncEntityType::PromptTag,
                    entity_sync_id: &link.sync_id,
                    rev: link.rev,
                    deleted_at: None,
                    now,
                },
                &payload,
            )
            .await?;
        }

        enqueue_prompt_tag_tombstones(
            &self.outbox,
            transaction,
            prompt_sync_id,
            &changes.removed,
            now,
        )
        .await
    }
}

/// Contexto de una resolución de tags ya persistida, listo para encolar su
/// sync junto con los enlaces añadidos/retirados (D-42).
struct TagSyncContext<'a> {
    resolved: &'a [ResolvedTag],
    changes: &'a TagSyncChanges,
    now: &'a str,
}

/// Datos leídos dentro de la transacción para armar el payload del prompt.
struct PromptSyncSnapshot {
    sync_id: String,
    rev: i64,
    title: String,
    body: String,
    category_sync_id: Option<String>,
    tags: Vec<String>,
    is_favorite: bool,
    status: String,
    current_version_number: i64,
    created_at: String,
    updated_at: String,
}

async fn load_prompt_sync_snapshot(
    transaction: &mut Transaction<'_, Sqlite>,
    prompt_id: i64,
) -> Result<PromptSyncSnapshot, StorageError> {
    let row = sqlx::query(
        "SELECT p.sync_id, p.rev, p.title, p.status, p.is_favorite,
                p.current_version_number, p.created_at, p.updated_at,
                v.body, c.sync_id AS category_sync_id
         FROM prompt p
         JOIN prompt_version v
           ON v.prompt_id = p.id AND v.version_number = p.current_version_number
         LEFT JOIN category c ON c.id = p.category_id
         WHERE p.id = ?1",
    )
    .bind(prompt_id)
    .fetch_one(&mut **transaction)
    .await?;

    let tags: Vec<String> = sqlx::query_scalar(
        "SELECT t.name
         FROM tag t
         JOIN prompt_tag pt ON pt.tag_id = t.id
         WHERE pt.prompt_id = ?1 AND pt.deleted_at IS NULL
         ORDER BY t.name COLLATE NOCASE ASC",
    )
    .bind(prompt_id)
    .fetch_all(&mut **transaction)
    .await?;

    Ok(PromptSyncSnapshot {
        sync_id: row.get("sync_id"),
        rev: row.get("rev"),
        title: row.get("title"),
        body: row.get("body"),
        category_sync_id: row.get("category_sync_id"),
        tags,
        is_favorite: row.get("is_favorite"),
        status: row.get("status"),
        current_version_number: row.get("current_version_number"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    })
}

async fn enqueue_version(
    outbox: &Arc<dyn OutboxRepo>,
    transaction: &mut Transaction<'_, Sqlite>,
    prompt_sync_id: &str,
    record: &NewVersionRecord,
    now: &str,
) -> Result<(), StorageError> {
    let payload = VersionSyncPayload {
        prompt_sync_id,
        version_number: record.version_number,
        title: &record.title,
        body: &record.body,
        body_size: record.body_size,
        token_estimate: record.token_estimate,
        change_kind: record.change_kind,
        editor_note: record.editor_note.as_deref(),
        created_at: &record.created_at,
    };
    enqueue_payload(
        outbox,
        transaction,
        &SyncOp {
            entity: SyncEntityType::PromptVersion,
            entity_sync_id: &record.sync_id,
            rev: 1,
            deleted_at: None,
            now,
        },
        &payload,
    )
    .await
}

async fn load_prompt_tag_links(
    transaction: &mut Transaction<'_, Sqlite>,
    prompt_id: i64,
) -> Result<Vec<PromptTagLink>, StorageError> {
    let rows = sqlx::query(
        "SELECT pt.sync_id, pt.rev, pt.prompt_id, pt.tag_id,
                t.sync_id AS tag_sync_id, pt.assigned_at
         FROM prompt_tag pt
         JOIN tag t ON t.id = pt.tag_id
         WHERE pt.prompt_id = ?1 AND pt.deleted_at IS NULL
         ORDER BY pt.tag_id ASC",
    )
    .bind(prompt_id)
    .fetch_all(&mut **transaction)
    .await?;

    Ok(rows
        .iter()
        .map(|row| PromptTagLink {
            sync_id: row.get("sync_id"),
            rev: row.get("rev"),
            prompt_id: row.get("prompt_id"),
            tag_id: row.get("tag_id"),
            tag_sync_id: row.get("tag_sync_id"),
            assigned_at: row.get("assigned_at"),
        })
        .collect())
}

async fn enqueue_prompt_tag_tombstones(
    outbox: &Arc<dyn OutboxRepo>,
    transaction: &mut Transaction<'_, Sqlite>,
    prompt_sync_id: &str,
    links: &[PromptTagLink],
    now: &str,
) -> Result<(), StorageError> {
    for link in links {
        let payload = PromptTagSyncPayload {
            prompt_sync_id,
            tag_sync_id: &link.tag_sync_id,
            assigned_at: &link.assigned_at,
        };
        enqueue_payload(
            outbox,
            transaction,
            &SyncOp {
                entity: SyncEntityType::PromptTag,
                entity_sync_id: &link.sync_id,
                rev: link.rev + 1,
                deleted_at: Some(now),
                now,
            },
            &payload,
        )
        .await?;
    }
    Ok(())
}

fn prepare_prompt(
    raw_title: Option<&str>,
    raw_body: &str,
    raw_tags: &[String],
) -> Result<PreparedPrompt, AppError> {
    let body = sanitize_prompt_body(raw_body.trim());
    errors::validate_prompt_body(&body)?;

    let provided_title = raw_title.unwrap_or_default().trim();
    let title = if provided_title.is_empty() {
        derive_title(&body)
    } else {
        provided_title.to_string()
    };
    errors::validate_prompt_title(&title)?;

    let tags = normalize_tag_names(raw_tags)?;
    let body_size = body.len() as i64;

    Ok(PreparedPrompt {
        title,
        preview: preview_of(&body),
        body,
        body_size,
        token_estimate: token_estimate(body_size),
        tags,
    })
}

async fn require_active_prompt(
    prompts: &Arc<dyn PromptWriterRepo>,
    transaction: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    prompt_id: i64,
) -> Result<PromptRowRecord, AppError> {
    let row = prompts
        .find_prompt(transaction, prompt_id)
        .await?
        .ok_or_else(|| not_found_prompt(prompt_id))?;

    if row.status == "trashed" {
        return Err(AppError::conflict(
            "prompt.trashed",
            "restaura el prompt desde la papelera antes de editarlo",
        ));
    }

    Ok(row)
}

async fn resolve_category(
    categories: &Arc<dyn CategoryRepo>,
    transaction: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    raw_id: Option<&IdString>,
) -> Result<Option<(i64, String)>, AppError> {
    match raw_id {
        Some(raw) => {
            let parsed = parse_id(raw, "categoryId")?;
            let name = load_category_name(categories, transaction, parsed).await?;
            Ok(Some((parsed, name)))
        }
        None => Ok(None),
    }
}

async fn load_prompt_tag_names(
    transaction: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    prompt_id: i64,
) -> Result<Vec<String>, AppError> {
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT t.name
         FROM tag t
         JOIN prompt_tag pt ON pt.tag_id = t.id
         WHERE pt.prompt_id = ?1 AND pt.deleted_at IS NULL",
    )
    .bind(prompt_id)
    .fetch_all(&mut **transaction)
    .await?;
    Ok(names)
}

fn join_tag_names(resolved: &[crate::repositories::ResolvedTag]) -> String {
    resolved
        .iter()
        .map(|tag| tag.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

fn not_found_prompt(prompt_id: i64) -> AppError {
    AppError::not_found(
        "prompt.not_found",
        format!("el prompt {prompt_id} no existe"),
    )
}

fn row_to_prompt(row: PromptRowRecord) -> Prompt {
    Prompt {
        id: row.id,
        uuid: row.uuid,
        title: row.title,
        current_version_number: row.current_version_number,
        status: if row.status == "trashed" {
            PromptStatus::Trashed
        } else {
            PromptStatus::Active
        },
        is_favorite: row.is_favorite,
        use_count: row.use_count,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

/// Título automático: primera línea no vacía, acotada.
fn derive_title(body: &str) -> String {
    let first_line = body.lines().find(|line| !line.trim().is_empty());
    let source = first_line.map_or(body.trim(), str::trim);
    source.chars().take(DERIVED_TITLE_CHARS).collect()
}

/// `body_preview` acotado por caracteres (no bytes): respeta límites de Unicode.
pub(crate) fn preview_of(body: &str) -> String {
    body.chars().take(PREVIEW_CHARS).collect()
}

/// Estimación de tokens: `bytes / CHARS_PER_TOKEN` (división entera redondeando arriba).
pub(crate) fn token_estimate(body_size: i64) -> i64 {
    (body_size + CHARS_PER_TOKEN - 1) / CHARS_PER_TOKEN
}

/// RN-09: normaliza y deduplica los nombres de tags entrantes, descartando los
/// vacíos. Devuelve la lista canónica a resolver.
pub(crate) fn normalize_tag_names(raw: &[String]) -> Result<Vec<String>, AppError> {
    use crate::domain::tag::validate_tag_name;

    let mut normalized: Vec<String> = Vec::with_capacity(raw.len());
    for name in raw {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            continue;
        }
        validate_tag_name(trimmed)?;
        normalized.push(trimmed.to_string());
    }

    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    normalized.retain(|name| seen.insert(name.to_ascii_lowercase()));

    if normalized.len() > errors::MAX_TAGS_PER_PROMPT {
        return Err(AppError::validation(
            "tag.too_many",
            format!(
                "un prompt no puede tener más de {} tags",
                errors::MAX_TAGS_PER_PROMPT
            ),
            Some("tags".to_string()),
        ));
    }

    Ok(normalized)
}

/// Convierte un [`IdString`] a `i64`.
///
/// # Errors
/// [`AppError`] de validación si el texto no es un entero válido.
pub(crate) fn parse_id(raw: &IdString, field: &'static str) -> Result<i64, AppError> {
    raw.0.parse::<i64>().map_err(|_| {
        AppError::validation(
            "prompt.id.invalid",
            format!("el id del campo {field} no es un número válido"),
            Some(field.to_string()),
        )
    })
}

/// Lee el nombre de la categoría asignada, verificando de paso que existe.
async fn load_category_name(
    categories: &Arc<dyn CategoryRepo>,
    transaction: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    category_id: i64,
) -> Result<String, AppError> {
    categories
        .find_by_id(transaction, category_id)
        .await?
        .map(|category| category.name)
        .ok_or_else(|| {
            AppError::not_found(
                "category.not_found",
                format!("la categoría {category_id} no existe"),
            )
        })
}

fn change_kind_for(source: CaptureSource) -> &'static str {
    match source {
        CaptureSource::Import => "import",
        _ => "initial",
    }
}
