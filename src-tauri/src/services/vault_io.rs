//! Exportación e importación JSON portable de la bóveda (H-10).

use std::collections::HashMap;
use std::sync::Arc;

use sqlx::Row;

use crate::domain::category::{child_path, validate_category_name};
use crate::domain::errors::{validate_prompt_body, validate_prompt_title};
use crate::domain::prompt::sanitize_prompt_body;
use crate::domain::sync::{new_ulid, SyncEntityType};
use crate::domain::tag::slugify;
use crate::dto::{
    PromptVersionDto, VaultCategoryDto, VaultExportDto, VaultImportSummaryDto, VaultPromptDto,
    VAULT_EXPORT_VERSION,
};
use crate::errors::AppError;
use crate::infrastructure::{clock::Clock, db::Database};
use crate::repositories::sqlite::{
    SqliteCategoryRepo, SqliteFtsIndex, SqliteOutboxRepo, SqliteTagRepo, SqliteVersionRepo,
};
use crate::repositories::{
    CategoryRepo, FtsIndex, FtsRecord, NewCategoryRecord, NewVersionRecord, OutboxRepo, TagRepo,
    VersionRepo,
};
use crate::services::prompt_writer::{normalize_tag_names, preview_of, token_estimate};
use crate::services::sync::{
    enqueue_payload, CategorySyncPayload, PromptSyncPayload, PromptTagSyncPayload, SyncOp,
    TagSyncPayload, VersionSyncPayload,
};

#[derive(Clone)]
pub struct VaultIoService {
    db: Database,
    clock: Arc<dyn Clock>,
    categories: Arc<dyn CategoryRepo>,
    tags: Arc<dyn TagRepo>,
    versions: Arc<dyn VersionRepo>,
    fts: Arc<dyn FtsIndex>,
    outbox: Arc<dyn OutboxRepo>,
}

impl VaultIoService {
    #[must_use]
    pub fn new(db: Database, clock: Arc<dyn Clock>) -> Self {
        Self {
            db,
            clock,
            categories: Arc::new(SqliteCategoryRepo),
            tags: Arc::new(SqliteTagRepo),
            versions: Arc::new(SqliteVersionRepo),
            fts: Arc::new(SqliteFtsIndex),
            outbox: Arc::new(SqliteOutboxRepo),
        }
    }

    /// Exporta categorías, prompts, versiones y tags a un DTO JSON portable.
    ///
    /// # Errors
    /// [`AppError`] `storage` si alguna lectura falla.
    pub async fn export_vault(&self) -> Result<VaultExportDto, AppError> {
        let pool = self.db.pool();

        let cat_rows = sqlx::query(
            "SELECT c.id, c.uuid, c.name, p.uuid AS parent_uuid, c.sort_order
             FROM category c
             LEFT JOIN category p ON p.id = c.parent_id
             ORDER BY c.path ASC, c.sort_order ASC",
        )
        .fetch_all(pool)
        .await?;

        let mut cat_uuid_by_id: HashMap<i64, String> = HashMap::new();
        let mut categories = Vec::with_capacity(cat_rows.len());
        for row in cat_rows {
            let id: i64 = row.get("id");
            let uuid: String = row.get("uuid");
            let sort_order: i64 = row.get("sort_order");
            cat_uuid_by_id.insert(id, uuid.clone());
            categories.push(VaultCategoryDto {
                uuid,
                name: row.get("name"),
                parent_uuid: row.get("parent_uuid"),
                sort_order: sort_order.into(),
            });
        }

        let prompt_rows = sqlx::query(
            "SELECT id, uuid, category_id, title, status, is_favorite, use_count, last_used_at, created_at, updated_at
             FROM prompt
             ORDER BY id ASC",
        )
        .fetch_all(pool)
        .await?;

        let mut prompts = Vec::with_capacity(prompt_rows.len());
        for row in prompt_rows {
            let prompt_id: i64 = row.get("id");
            let category_id: Option<i64> = row.get("category_id");
            let use_count: i64 = row.get("use_count");

            let tags: Vec<String> = sqlx::query_scalar(
                "SELECT t.name
                 FROM tag t
                 JOIN prompt_tag pt ON pt.tag_id = t.id
                 WHERE pt.prompt_id = ?1 AND pt.deleted_at IS NULL
                 ORDER BY t.name COLLATE NOCASE ASC",
            )
            .bind(prompt_id)
            .fetch_all(pool)
            .await?;

            let version_rows = sqlx::query(
                "SELECT version_number, title, body, body_size, token_estimate, change_kind, editor_note, created_at
                 FROM prompt_version
                 WHERE prompt_id = ?1
                 ORDER BY version_number ASC",
            )
            .bind(prompt_id)
            .fetch_all(pool)
            .await?;

            let versions = version_rows
                .into_iter()
                .map(|v| {
                    let version_number: i64 = v.get("version_number");
                    let body_size: i64 = v.get("body_size");
                    let token_est: i64 = v.get("token_estimate");
                    PromptVersionDto {
                        version_number: version_number.into(),
                        title: v.get("title"),
                        body: v.get("body"),
                        body_size: body_size.into(),
                        token_estimate: token_est.into(),
                        change_kind: v.get("change_kind"),
                        editor_note: v.get("editor_note"),
                        created_at: v.get("created_at"),
                    }
                })
                .collect();

            prompts.push(VaultPromptDto {
                uuid: row.get("uuid"),
                title: row.get("title"),
                category_uuid: category_id.and_then(|id| cat_uuid_by_id.get(&id).cloned()),
                status: row.get("status"),
                is_favorite: row.get("is_favorite"),
                use_count: use_count.into(),
                last_used_at: row.get("last_used_at"),
                created_at: row.get("created_at"),
                updated_at: row.get("updated_at"),
                tags,
                versions,
            });
        }

        Ok(VaultExportDto {
            schema_version: VAULT_EXPORT_VERSION,
            exported_at: self.clock.now_iso(),
            categories,
            prompts,
        })
    }

    /// Importa un respaldo JSON de forma transaccional e idempotente por `uuid`.
    ///
    /// # Errors
    /// [`AppError`] `validation` (versión no soportada o datos inválidos) o `storage`.
    pub async fn import_vault(
        &self,
        payload: VaultExportDto,
    ) -> Result<VaultImportSummaryDto, AppError> {
        if payload.schema_version != VAULT_EXPORT_VERSION {
            return Err(AppError::validation(
                "vault.unsupported_version",
                format!(
                    "versión de respaldo {} no soportada",
                    payload.schema_version
                ),
                Some("schemaVersion".to_string()),
            ));
        }

        let mut transaction = self.db.begin_write().await?;
        let now = self.clock.now_iso();

        let ImportedCategories {
            ids_by_uuid: cat_ids_by_uuid,
            names_by_uuid: cat_names_by_uuid,
            sync_ids_by_uuid: cat_sync_ids_by_uuid,
            created: categories_created,
        } = import_categories(
            &self.categories,
            &self.outbox,
            &mut transaction,
            &payload.categories,
            &now,
        )
        .await?;

        let mut prompts_imported: i64 = 0;
        let mut prompts_skipped: i64 = 0;

        for item in &payload.prompts {
            let exists: Option<i64> = sqlx::query_scalar("SELECT id FROM prompt WHERE uuid = ?1")
                .bind(&item.uuid)
                .fetch_optional(&mut *transaction)
                .await?;
            if exists.is_some() {
                prompts_skipped += 1;
                continue;
            }

            if item.versions.is_empty() {
                return Err(AppError::validation(
                    "vault.invalid_prompt",
                    "un prompt del respaldo no tiene versiones",
                    None,
                ));
            }

            let wanted_tags = normalize_tag_names(&item.tags)?;
            let category_id = item
                .category_uuid
                .as_deref()
                .and_then(|u| cat_ids_by_uuid.get(u).copied());
            let category_name = item
                .category_uuid
                .as_deref()
                .and_then(|u| cat_names_by_uuid.get(u).map(String::as_str))
                .unwrap_or("");
            let category_sync_id = item
                .category_uuid
                .as_deref()
                .and_then(|u| cat_sync_ids_by_uuid.get(u).cloned());

            // La última versión del historial define el estado vigente.
            let latest = item.versions.last().ok_or_else(|| {
                AppError::validation("vault.invalid_prompt", "prompt sin versión vigente", None)
            })?;
            let current_title = latest.title.trim();
            validate_prompt_title(current_title)?;
            let current_body = sanitize_prompt_body(latest.body.trim());
            validate_prompt_body(&current_body)?;

            let current_version_number: i64 = latest
                .version_number
                .0
                .parse()
                .unwrap_or(i64::try_from(item.versions.len()).unwrap_or(1));
            let use_count: i64 = item.use_count.0.parse().unwrap_or(0).max(0);
            let status = if item.status == "trashed" {
                "trashed"
            } else {
                "active"
            };
            let trashed_at = (status == "trashed").then_some(item.updated_at.as_str());

            let prompt_sync_id = new_ulid();
            let prompt_id: i64 = sqlx::query_scalar(
                "INSERT INTO prompt
                    (uuid, sync_id, category_id, current_version_number, title, body_preview,
                     status, is_favorite, use_count, last_used_at, created_at, updated_at, trashed_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                 RETURNING id",
            )
            .bind(&item.uuid)
            .bind(&prompt_sync_id)
            .bind(category_id)
            .bind(current_version_number)
            .bind(current_title)
            .bind(preview_of(&current_body))
            .bind(status)
            .bind(item.is_favorite)
            .bind(use_count)
            .bind(&item.last_used_at)
            .bind(&item.created_at)
            .bind(&item.updated_at)
            .bind(trashed_at)
            .fetch_one(&mut *transaction)
            .await?;

            for version in &item.versions {
                let v_body = sanitize_prompt_body(&version.body);
                validate_prompt_body(&v_body)?;
                validate_prompt_title(version.title.trim())?;
                let v_num: i64 = version.version_number.0.parse().map_err(|_| {
                    AppError::validation("vault.invalid_prompt", "número de versión inválido", None)
                })?;
                let v_size = v_body.len() as i64;
                let record = NewVersionRecord {
                    prompt_id,
                    sync_id: new_ulid(),
                    version_number: v_num,
                    title: version.title.trim().to_string(),
                    body: v_body,
                    body_size: v_size,
                    token_estimate: token_estimate(v_size),
                    change_kind: normalize_change_kind(&version.change_kind),
                    editor_note: version.editor_note.clone(),
                    created_at: version.created_at.clone(),
                };
                self.versions
                    .insert_version(&mut transaction, &record)
                    .await?;

                // D-42: cada versión importada se encola como entidad inmutable.
                let version_payload = VersionSyncPayload {
                    prompt_sync_id: &prompt_sync_id,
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
                    &self.outbox,
                    &mut transaction,
                    &SyncOp {
                        entity: SyncEntityType::PromptVersion,
                        entity_sync_id: &record.sync_id,
                        rev: 1,
                        deleted_at: None,
                        now: &now,
                    },
                    &version_payload,
                )
                .await?;
            }

            let resolved_tags = self
                .tags
                .resolve_tags(&mut transaction, &wanted_tags, &now)
                .await?;
            let tag_ids: Vec<i64> = resolved_tags.iter().map(|t| t.id).collect();
            let attached = self
                .tags
                .attach_tags(&mut transaction, prompt_id, &tag_ids, &now)
                .await?;

            // Tags creados/reactivados por la importación.
            for tag in resolved_tags.iter().filter(|tag| tag.needs_sync()) {
                let tag_payload = TagSyncPayload {
                    name: &tag.name,
                    slug: &tag.slug,
                    color: None,
                    status: "active",
                    created_at: &tag.created_at,
                    updated_at: &tag.updated_at,
                };
                enqueue_payload(
                    &self.outbox,
                    &mut transaction,
                    &SyncOp {
                        entity: SyncEntityType::Tag,
                        entity_sync_id: &tag.sync_id,
                        rev: tag.rev,
                        deleted_at: None,
                        now: &now,
                    },
                    &tag_payload,
                )
                .await?;
            }
            for link in &attached {
                let link_payload = PromptTagSyncPayload {
                    prompt_sync_id: &prompt_sync_id,
                    tag_sync_id: &link.tag_sync_id,
                    assigned_at: &link.assigned_at,
                };
                enqueue_payload(
                    &self.outbox,
                    &mut transaction,
                    &SyncOp {
                        entity: SyncEntityType::PromptTag,
                        entity_sync_id: &link.sync_id,
                        rev: link.rev,
                        deleted_at: None,
                        now: &now,
                    },
                    &link_payload,
                )
                .await?;
            }

            let tags_csv = resolved_tags
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            self.fts
                .index_new_prompt(
                    &mut transaction,
                    FtsRecord {
                        prompt_id,
                        title: current_title,
                        body: &current_body,
                        tags: &tags_csv,
                        category: category_name,
                    },
                )
                .await?;

            // D-42: snapshot del prompt importado (rev 1).
            let tag_names: Vec<String> = resolved_tags.iter().map(|tag| tag.name.clone()).collect();
            let prompt_payload = PromptSyncPayload {
                title: current_title,
                body: &current_body,
                category_sync_id: category_sync_id.as_deref(),
                tags: &tag_names,
                is_favorite: item.is_favorite,
                status,
                current_version_number,
                created_at: &item.created_at,
                updated_at: &item.updated_at,
            };
            enqueue_payload(
                &self.outbox,
                &mut transaction,
                &SyncOp {
                    entity: SyncEntityType::Prompt,
                    entity_sync_id: &prompt_sync_id,
                    rev: 1,
                    deleted_at: None,
                    now: &now,
                },
                &prompt_payload,
            )
            .await?;

            prompts_imported += 1;
        }

        transaction.commit().await?;

        Ok(VaultImportSummaryDto {
            categories_created: categories_created.into(),
            prompts_imported: prompts_imported.into(),
            prompts_skipped: prompts_skipped.into(),
        })
    }
}

struct ImportedCategories {
    ids_by_uuid: HashMap<String, i64>,
    names_by_uuid: HashMap<String, String>,
    sync_ids_by_uuid: HashMap<String, String>,
    created: i64,
}

async fn import_categories(
    repo: &Arc<dyn CategoryRepo>,
    outbox: &Arc<dyn OutboxRepo>,
    transaction: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    categories: &[VaultCategoryDto],
    now: &str,
) -> Result<ImportedCategories, AppError> {
    let mut ids_by_uuid: HashMap<String, i64> = HashMap::new();
    let mut paths_by_id: HashMap<i64, String> = HashMap::new();
    let mut names_by_uuid: HashMap<String, String> = HashMap::new();
    let mut sync_ids_by_id: HashMap<i64, String> = HashMap::new();
    let mut sync_ids_by_uuid: HashMap<String, String> = HashMap::new();

    let existing = sqlx::query("SELECT id, uuid, sync_id, name, path FROM category")
        .fetch_all(&mut **transaction)
        .await?;
    for row in existing {
        let id: i64 = row.get("id");
        let uuid: String = row.get("uuid");
        let sync_id: String = row.get("sync_id");
        let name: String = row.get("name");
        let path: String = row.get("path");
        ids_by_uuid.insert(uuid.clone(), id);
        paths_by_id.insert(id, path);
        names_by_uuid.insert(uuid.clone(), name);
        sync_ids_by_id.insert(id, sync_id.clone());
        sync_ids_by_uuid.insert(uuid, sync_id);
    }

    let mut remaining: Vec<&VaultCategoryDto> = categories.iter().collect();
    let mut created: i64 = 0;

    while !remaining.is_empty() {
        let mut next_round = Vec::new();
        let mut progressed = false;

        for cat in remaining {
            if ids_by_uuid.contains_key(&cat.uuid) {
                progressed = true;
                continue;
            }
            let parent_id = match cat.parent_uuid.as_deref() {
                None => None,
                Some(p_uuid) => {
                    if let Some(&pid) = ids_by_uuid.get(p_uuid) {
                        Some(pid)
                    } else {
                        next_round.push(cat);
                        continue;
                    }
                }
            };

            let name = cat.name.trim();
            validate_category_name(name)?;

            // Si ya existe un hermano con el mismo nombre (RN-10), se reutiliza.
            if let Some(existing_id) = repo.find_by_name(transaction, parent_id, name).await? {
                if let Some(record) = repo.find_by_id(transaction, existing_id).await? {
                    ids_by_uuid.insert(cat.uuid.clone(), record.id);
                    paths_by_id.insert(record.id, record.path);
                    names_by_uuid.insert(cat.uuid.clone(), record.name);
                    sync_ids_by_id.insert(record.id, record.sync_id.clone());
                    sync_ids_by_uuid.insert(cat.uuid.clone(), record.sync_id);
                }
                progressed = true;
                continue;
            }

            let sort_order: i64 = cat.sort_order.0.parse().unwrap_or(0);
            let slug = slugify(name);
            let sync_id = new_ulid();
            let id = repo
                .create_category(
                    transaction,
                    &NewCategoryRecord {
                        uuid: cat.uuid.clone(),
                        sync_id: sync_id.clone(),
                        name: name.to_string(),
                        slug: slug.clone(),
                        parent_id,
                        path: "/".to_string(),
                        sort_order,
                        created_at: now.to_string(),
                    },
                )
                .await?;
            let parent_path = parent_id
                .and_then(|pid| paths_by_id.get(&pid).map(String::as_str))
                .unwrap_or("/");
            let path = child_path(parent_path, id);
            repo.update_path(transaction, id, &path, now).await?;

            // D-42: la categoría importada nace con rev 1 y se encola con el
            // path final ya calculado.
            let parent_sync_id = parent_id.and_then(|pid| sync_ids_by_id.get(&pid).cloned());
            let payload = CategorySyncPayload {
                name,
                slug: &slug,
                parent_sync_id: parent_sync_id.as_deref(),
                path: &path,
                sort_order,
                created_at: now,
                updated_at: now,
            };
            enqueue_payload(
                outbox,
                transaction,
                &SyncOp {
                    entity: SyncEntityType::Category,
                    entity_sync_id: &sync_id,
                    rev: 1,
                    deleted_at: None,
                    now,
                },
                &payload,
            )
            .await?;

            ids_by_uuid.insert(cat.uuid.clone(), id);
            paths_by_id.insert(id, path);
            names_by_uuid.insert(cat.uuid.clone(), name.to_string());
            sync_ids_by_id.insert(id, sync_id.clone());
            sync_ids_by_uuid.insert(cat.uuid.clone(), sync_id);
            created += 1;
            progressed = true;
        }

        if !progressed {
            return Err(AppError::validation(
                "vault.invalid_category_tree",
                "el respaldo contiene categorías con padres faltantes o cíclicos",
                None,
            ));
        }
        remaining = next_round;
    }

    Ok(ImportedCategories {
        ids_by_uuid,
        names_by_uuid,
        sync_ids_by_uuid,
        created,
    })
}

fn normalize_change_kind(raw: &str) -> &'static str {
    match raw {
        "initial" => "initial",
        "edit" => "edit",
        "restore" => "restore",
        _ => "import",
    }
}
