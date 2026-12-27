//! Aplicación atómica de cambios remotos de sincronización sobre SQLite
//! (D-42, Fase 3).
//!
//! Cada lote remoto se aplica en UNA transacción (`BEGIN IMMEDIATE`) junto con
//! la reconstrucción de derivados (paths de categorías, uso de tags, índice
//! FTS) y el avance del cursor. Un cambio en `excluded` (conflicto local sin
//! resolver) se omite para no pisar datos locales. Las colisiones de clave
//! natural con filas locales se preservan: se omite el cambio remoto en vez de
//! sobrescribir la identidad local.

use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use sqlx::{Row, Sqlite, SqlitePool, Transaction};

use crate::community::apply::{
    parse_category, parse_prompt, parse_prompt_tag, parse_tag, parse_version, CategoryPayload,
    PromptPayload, TagPayload, VersionPayload,
};
use crate::domain::sync::SyncEntityType;
use crate::repositories::sqlite::SqliteFtsIndex;
use crate::repositories::{
    FtsIndex, FtsRecord, RemoteSyncChange, StorageError, SyncApplyBatch, SyncApplyRepo,
    SyncApplyReport,
};

/// Caracteres del cuerpo que se denormalizan en `body_preview` (D-11).
const PREVIEW_CHARS: usize = 500;
/// Heurística de tokens para español (aproximada; solo métrica), igual que
/// `PromptWriter`: `ceil(bytes / 5)`.
const CHARS_PER_TOKEN: i64 = 5;

#[derive(Debug, Default, Clone, Copy)]
pub struct SqliteSyncApplyRepo;

struct ApplyContext {
    applied: i64,
    skipped: i64,
    affected_prompts: HashSet<i64>,
    affected_categories: HashSet<i64>,
    affected_tags: HashSet<i64>,
}

impl ApplyContext {
    fn new() -> Self {
        Self {
            applied: 0,
            skipped: 0,
            affected_prompts: HashSet::new(),
            affected_categories: HashSet::new(),
            affected_tags: HashSet::new(),
        }
    }

    fn mark_applied(&mut self) {
        self.applied = self.applied.saturating_add(1);
    }

    fn mark_skipped(&mut self) {
        self.skipped = self.skipped.saturating_add(1);
    }
}

fn preview_of(body: &str) -> String {
    body.chars().take(PREVIEW_CHARS).collect()
}

fn token_estimate(body_size: i64) -> i64 {
    (body_size.saturating_add(CHARS_PER_TOKEN - 1)) / CHARS_PER_TOKEN
}

#[async_trait]
impl SyncApplyRepo for SqliteSyncApplyRepo {
    async fn apply_batch(
        &self,
        pool: &SqlitePool,
        batch: SyncApplyBatch<'_>,
    ) -> Result<SyncApplyReport, StorageError> {
        let SyncApplyBatch {
            changes,
            excluded,
            cursor,
            applied_at,
        } = batch;
        let mut transaction = pool.begin_with("BEGIN IMMEDIATE").await?;
        let mut ctx = ApplyContext::new();
        let excluded_set: HashSet<&str> = excluded.iter().map(String::as_str).collect();

        let mut categories = Vec::new();
        let mut tags = Vec::new();
        let mut prompts = Vec::new();
        let mut versions = Vec::new();
        let mut prompt_tags = Vec::new();

        for change in changes {
            if excluded_set.contains(change.sync_id.as_str()) {
                ctx.mark_skipped();
                continue;
            }
            match change.entity_type {
                SyncEntityType::Category => categories.push(change),
                SyncEntityType::Tag => tags.push(change),
                SyncEntityType::Prompt => prompts.push(change),
                SyncEntityType::PromptVersion => versions.push(change),
                SyncEntityType::PromptTag => prompt_tags.push(change),
            }
        }

        apply_categories(&mut transaction, &categories, &mut ctx).await?;
        apply_tags(&mut transaction, &tags, &mut ctx).await?;
        apply_prompts(&mut transaction, &prompts, &mut ctx).await?;
        apply_versions(&mut transaction, &versions, &mut ctx).await?;
        apply_prompt_tags(&mut transaction, &prompt_tags, &mut ctx).await?;

        rebuild_category_paths(&mut transaction).await?;
        reconcile_tag_usage(&mut transaction).await?;

        let affected_categories = ctx.affected_categories.clone();
        let affected_tags = ctx.affected_tags.clone();
        collect_prompts_for_categories(&mut transaction, &affected_categories, &mut ctx).await?;
        collect_prompts_for_tags(&mut transaction, &affected_tags, &mut ctx).await?;
        reindex_prompts(&mut transaction, &ctx.affected_prompts).await?;

        let cursor_value = if cursor.is_empty() {
            None
        } else {
            Some(cursor)
        };
        sqlx::query(
            "UPDATE sync_state
             SET cursor = ?1, last_sync_at = ?2, last_error = NULL
             WHERE singleton = 1",
        )
        .bind(cursor_value)
        .bind(applied_at)
        .execute(&mut *transaction)
        .await?;

        transaction.commit().await?;
        Ok(SyncApplyReport {
            applied: ctx.applied,
            skipped: ctx.skipped,
        })
    }
}

// ── Categorías ───────────────────────────────────────────────────────────────

async fn fetch_category_by_sync_id(
    transaction: &mut Transaction<'_, Sqlite>,
    sync_id: &str,
) -> Result<Option<(i64, bool)>, StorageError> {
    let row = sqlx::query("SELECT id, deleted_at FROM category WHERE sync_id = ?1")
        .bind(sync_id)
        .fetch_optional(&mut **transaction)
        .await?;
    Ok(row.map(|row| {
        let deleted: Option<String> = row.get("deleted_at");
        (row.get("id"), deleted.is_some())
    }))
}

async fn apply_categories(
    transaction: &mut Transaction<'_, Sqlite>,
    changes: &[&RemoteSyncChange],
    ctx: &mut ApplyContext,
) -> Result<(), StorageError> {
    let mut pending: Vec<(String, i64, CategoryPayload)> = Vec::new();
    for change in changes {
        if let Some(deleted_at) = change.deleted_at.as_deref() {
            match fetch_category_by_sync_id(transaction, &change.sync_id).await? {
                Some((id, _)) => {
                    sqlx::query(
                        "UPDATE category
                         SET deleted_at = ?2, rev = MAX(rev, ?3)
                         WHERE id = ?1",
                    )
                    .bind(id)
                    .bind(deleted_at)
                    .bind(change.server_rev.max(1))
                    .execute(&mut **transaction)
                    .await?;
                    ctx.affected_categories.insert(id);
                    ctx.mark_applied();
                }
                None => ctx.mark_skipped(),
            }
            continue;
        }
        let Some(payload) = parse_category(&change.payload) else {
            ctx.mark_skipped();
            continue;
        };
        pending.push((change.sync_id.clone(), change.server_rev.max(1), payload));
    }

    // Resolución de padres diferida dentro del lote: un hijo puede llegar
    // antes que su padre en el mismo lote. Si tras una pasada no hay progreso
    // (ciclo o padre ausente), se aplica como raíz para no bloquear el lote.
    let mut guard = pending.len().saturating_add(2);
    while !pending.is_empty() && guard > 0 {
        guard = guard.saturating_sub(1);
        let pending_count = pending.len();
        let pending_ids: HashSet<String> = pending
            .iter()
            .map(|(sync_id, _, _)| sync_id.clone())
            .collect();
        let mut next = Vec::new();
        let mut progress = false;

        for (sync_id, server_rev, payload) in pending {
            let parent_id = match payload.parent_sync_id.as_deref() {
                None => None,
                Some(parent_sync) if parent_sync == sync_id => None,
                Some(parent_sync) => {
                    match fetch_category_by_sync_id(transaction, parent_sync).await? {
                        Some((id, deleted)) => {
                            if deleted {
                                None
                            } else {
                                Some(id)
                            }
                        }
                        None if pending_ids.contains(parent_sync) => {
                            next.push((sync_id, server_rev, payload));
                            continue;
                        }
                        None => None,
                    }
                }
            };
            apply_one_category(
                transaction,
                CategoryUpdate {
                    sync_id: &sync_id,
                    server_rev,
                    payload: &payload,
                    parent_id,
                },
                ctx,
            )
            .await?;
            progress = true;
        }

        if next.len() == pending_count || !progress {
            for (sync_id, server_rev, payload) in next {
                apply_one_category(
                    transaction,
                    CategoryUpdate {
                        sync_id: &sync_id,
                        server_rev,
                        payload: &payload,
                        parent_id: None,
                    },
                    ctx,
                )
                .await?;
            }
            break;
        }
        pending = next;
    }

    Ok(())
}

struct CategoryUpdate<'a> {
    sync_id: &'a str,
    server_rev: i64,
    payload: &'a CategoryPayload,
    parent_id: Option<i64>,
}

async fn apply_one_category(
    transaction: &mut Transaction<'_, Sqlite>,
    update: CategoryUpdate<'_>,
    ctx: &mut ApplyContext,
) -> Result<(), StorageError> {
    let CategoryUpdate {
        sync_id,
        server_rev,
        payload,
        parent_id,
    } = update;
    let existing: Option<i64> = sqlx::query_scalar("SELECT id FROM category WHERE sync_id = ?1")
        .bind(sync_id)
        .fetch_optional(&mut **transaction)
        .await?;

    // RN-10: unicidad por (parent_id, name). Si otra fila local ocupa la clave
    // natural, se preserva la fila local y se omite este cambio.
    let duplicate: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM category
         WHERE parent_id IS ?1 AND name = ?2
           AND (?3 IS NULL OR id != ?3)
         LIMIT 1",
    )
    .bind(parent_id)
    .bind(&payload.name)
    .bind(existing)
    .fetch_optional(&mut **transaction)
    .await?;
    if duplicate.is_some() {
        ctx.mark_skipped();
        return Ok(());
    }

    let updated_at = if payload.updated_at.is_empty() {
        &payload.created_at
    } else {
        &payload.updated_at
    };
    if let Some(id) = existing {
        sqlx::query(
            "UPDATE category
             SET name = ?2, slug = ?3, parent_id = ?4, sort_order = ?5,
                 deleted_at = NULL, rev = MAX(rev, ?6), updated_at = ?7
             WHERE id = ?1",
        )
        .bind(id)
        .bind(&payload.name)
        .bind(&payload.slug)
        .bind(parent_id)
        .bind(payload.sort_order.unwrap_or(0))
        .bind(server_rev)
        .bind(updated_at)
        .execute(&mut **transaction)
        .await?;
        ctx.affected_categories.insert(id);
        ctx.mark_applied();
    } else {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO category
                (uuid, sync_id, parent_id, name, slug, path, sort_order,
                 created_at, updated_at, deleted_at, rev)
             VALUES (?1, ?2, ?3, ?4, ?5, '', ?6, ?7, ?8, NULL, ?9)
             RETURNING id",
        )
        .bind(uuid::Uuid::now_v7().to_string())
        .bind(sync_id)
        .bind(parent_id)
        .bind(&payload.name)
        .bind(&payload.slug)
        .bind(payload.sort_order.unwrap_or(0))
        .bind(&payload.created_at)
        .bind(updated_at)
        .bind(server_rev)
        .fetch_one(&mut **transaction)
        .await?;
        ctx.affected_categories.insert(id);
        ctx.mark_applied();
    }
    Ok(())
}

async fn rebuild_category_paths(
    transaction: &mut Transaction<'_, Sqlite>,
) -> Result<(), StorageError> {
    let rows = sqlx::query("SELECT id, parent_id, deleted_at, path FROM category")
        .fetch_all(&mut **transaction)
        .await?;
    let mut parents: HashMap<i64, Option<i64>> = HashMap::with_capacity(rows.len());
    let mut deleted: HashMap<i64, bool> = HashMap::with_capacity(rows.len());
    let mut paths: HashMap<i64, String> = HashMap::with_capacity(rows.len());
    for row in &rows {
        let id: i64 = row.get("id");
        let parent_id: Option<i64> = row.get("parent_id");
        let deleted_at: Option<String> = row.get("deleted_at");
        parents.insert(id, parent_id);
        deleted.insert(id, deleted_at.is_some());
        paths.insert(id, row.get("path"));
    }

    for row in &rows {
        let id: i64 = row.get("id");
        let computed = canonical_path(id, &parents, &deleted);
        let current: String = row.get("path");
        if current != computed {
            sqlx::query("UPDATE category SET path = ?2 WHERE id = ?1")
                .bind(id)
                .bind(&computed)
                .execute(&mut **transaction)
                .await?;
        }
    }
    Ok(())
}

/// Ruta materializada canónica (`/abuelo/padre/hijo/`). Un padre ausente o
/// tombstoned corta la cadena: el hijo pasa a comportarse como raíz para que
/// no queden rutas colgando de categorías ocultas. Un ciclo defensivo también
/// corta la cadena.
fn canonical_path(
    start: i64,
    parents: &HashMap<i64, Option<i64>>,
    deleted: &HashMap<i64, bool>,
) -> String {
    let mut chain: Vec<i64> = Vec::new();
    let mut seen: HashSet<i64> = HashSet::new();
    let mut current = Some(start);
    while let Some(id) = current {
        if !seen.insert(id) {
            break;
        }
        chain.push(id);
        match parents.get(&id).copied().flatten() {
            Some(parent_id) => {
                let parent_exists = parents.contains_key(&parent_id);
                let parent_deleted = deleted.get(&parent_id).copied().unwrap_or(false);
                if parent_exists && !parent_deleted {
                    current = Some(parent_id);
                } else {
                    current = None;
                }
            }
            None => current = None,
        }
    }
    let mut path = String::from("/");
    for id in chain.iter().rev() {
        path.push_str(&id.to_string());
        path.push('/');
    }
    path
}

// ── Tags ─────────────────────────────────────────────────────────────────────

async fn apply_tags(
    transaction: &mut Transaction<'_, Sqlite>,
    changes: &[&RemoteSyncChange],
    ctx: &mut ApplyContext,
) -> Result<(), StorageError> {
    for change in changes {
        if let Some(deleted_at) = change.deleted_at.as_deref() {
            let id: Option<i64> = sqlx::query_scalar("SELECT id FROM tag WHERE sync_id = ?1")
                .bind(&change.sync_id)
                .fetch_optional(&mut **transaction)
                .await?;
            if let Some(id) = id {
                sqlx::query(
                    "UPDATE tag
                     SET deleted_at = ?2, status = 'trashed', rev = MAX(rev, ?3)
                     WHERE id = ?1",
                )
                .bind(id)
                .bind(deleted_at)
                .bind(change.server_rev.max(1))
                .execute(&mut **transaction)
                .await?;
                ctx.affected_tags.insert(id);
                ctx.mark_applied();
            } else {
                ctx.mark_skipped();
            }
            continue;
        }
        let Some(payload) = parse_tag(&change.payload) else {
            ctx.mark_skipped();
            continue;
        };
        apply_one_tag(
            transaction,
            &change.sync_id,
            change.server_rev.max(1),
            &payload,
            ctx,
        )
        .await?;
    }
    Ok(())
}

async fn apply_one_tag(
    transaction: &mut Transaction<'_, Sqlite>,
    sync_id: &str,
    server_rev: i64,
    payload: &TagPayload,
    ctx: &mut ApplyContext,
) -> Result<(), StorageError> {
    let existing: Option<i64> = sqlx::query_scalar("SELECT id FROM tag WHERE sync_id = ?1")
        .bind(sync_id)
        .fetch_optional(&mut **transaction)
        .await?;
    // `tag.name` es UNIQUE en todos los estados: otra fila con el mismo nombre
    // es una colisión de clave natural y se preserva la local.
    let duplicate: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM tag
         WHERE name = ?1 AND (?2 IS NULL OR id != ?2)
         LIMIT 1",
    )
    .bind(&payload.name)
    .bind(existing)
    .fetch_optional(&mut **transaction)
    .await?;
    if duplicate.is_some() {
        ctx.mark_skipped();
        return Ok(());
    }

    let status = payload.status.as_deref().unwrap_or("active");
    let updated_at = if payload.updated_at.is_empty() {
        &payload.created_at
    } else {
        &payload.updated_at
    };
    if let Some(id) = existing {
        sqlx::query(
            "UPDATE tag
             SET name = ?2, slug = ?3, color = ?4, status = ?5,
                 deleted_at = NULL, rev = MAX(rev, ?6), updated_at = ?7
             WHERE id = ?1",
        )
        .bind(id)
        .bind(&payload.name)
        .bind(&payload.slug)
        .bind(payload.color.as_deref())
        .bind(status)
        .bind(server_rev)
        .bind(updated_at)
        .execute(&mut **transaction)
        .await?;
        ctx.affected_tags.insert(id);
        ctx.mark_applied();
    } else {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO tag
                (uuid, sync_id, name, slug, color, usage_count, status,
                 created_at, updated_at, deleted_at, rev)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?7, ?8, NULL, ?9)
             RETURNING id",
        )
        .bind(uuid::Uuid::now_v7().to_string())
        .bind(sync_id)
        .bind(&payload.name)
        .bind(&payload.slug)
        .bind(payload.color.as_deref())
        .bind(status)
        .bind(&payload.created_at)
        .bind(updated_at)
        .bind(server_rev)
        .fetch_one(&mut **transaction)
        .await?;
        ctx.affected_tags.insert(id);
        ctx.mark_applied();
    }
    Ok(())
}

async fn reconcile_tag_usage(
    transaction: &mut Transaction<'_, Sqlite>,
) -> Result<(), StorageError> {
    sqlx::query(
        "UPDATE tag
         SET usage_count = (
             SELECT COUNT(*)
             FROM prompt_tag pt
             JOIN prompt p ON p.id = pt.prompt_id
             WHERE pt.tag_id = tag.id
               AND pt.deleted_at IS NULL
               AND p.deleted_at IS NULL
         )",
    )
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

// ── Prompts ──────────────────────────────────────────────────────────────────

async fn resolve_category_id(
    transaction: &mut Transaction<'_, Sqlite>,
    category_sync_id: Option<&str>,
) -> Result<Option<i64>, StorageError> {
    let Some(sync_id) = category_sync_id else {
        return Ok(None);
    };
    let id: Option<i64> =
        sqlx::query_scalar("SELECT id FROM category WHERE sync_id = ?1 AND deleted_at IS NULL")
            .bind(sync_id)
            .fetch_optional(&mut **transaction)
            .await?;
    Ok(id)
}

async fn apply_prompts(
    transaction: &mut Transaction<'_, Sqlite>,
    changes: &[&RemoteSyncChange],
    ctx: &mut ApplyContext,
) -> Result<(), StorageError> {
    for change in changes {
        if let Some(deleted_at) = change.deleted_at.as_deref() {
            let id: Option<i64> = sqlx::query_scalar("SELECT id FROM prompt WHERE sync_id = ?1")
                .bind(&change.sync_id)
                .fetch_optional(&mut **transaction)
                .await?;
            if let Some(id) = id {
                sqlx::query(
                    "UPDATE prompt
                     SET status = 'trashed', deleted_at = ?2, trashed_at = ?2,
                         rev = MAX(rev, ?3)
                     WHERE id = ?1",
                )
                .bind(id)
                .bind(deleted_at)
                .bind(change.server_rev.max(1))
                .execute(&mut **transaction)
                .await?;
                ctx.affected_prompts.insert(id);
                ctx.mark_applied();
            } else {
                ctx.mark_skipped();
            }
            continue;
        }
        let Some(payload) = parse_prompt(&change.payload) else {
            ctx.mark_skipped();
            continue;
        };
        apply_one_prompt(
            transaction,
            &change.sync_id,
            change.server_rev.max(1),
            &payload,
            ctx,
        )
        .await?;
    }
    Ok(())
}

async fn apply_one_prompt(
    transaction: &mut Transaction<'_, Sqlite>,
    sync_id: &str,
    server_rev: i64,
    payload: &PromptPayload,
    ctx: &mut ApplyContext,
) -> Result<(), StorageError> {
    let category_id = resolve_category_id(transaction, payload.category_sync_id.as_deref()).await?;
    let existing: Option<i64> = sqlx::query_scalar("SELECT id FROM prompt WHERE sync_id = ?1")
        .bind(sync_id)
        .fetch_optional(&mut **transaction)
        .await?;

    let preview = preview_of(&payload.body);
    let status = payload.status.as_deref().unwrap_or("active");
    let current_version = payload.current_version_number.unwrap_or(1).max(1);
    let favorite: i64 = if payload.is_favorite { 1 } else { 0 };
    let trashed_at: Option<&str> = if status == "trashed" {
        Some(payload.updated_at.as_str())
    } else {
        None
    };
    let updated_at = if payload.updated_at.is_empty() {
        &payload.created_at
    } else {
        &payload.updated_at
    };

    if let Some(id) = existing {
        sqlx::query(
            "UPDATE prompt
             SET title = ?2, body_preview = ?3, category_id = ?4,
                 current_version_number = ?5, status = ?6, is_favorite = ?7,
                 trashed_at = ?8, deleted_at = NULL, updated_at = ?9,
                 rev = MAX(rev, ?10)
             WHERE id = ?1",
        )
        .bind(id)
        .bind(&payload.title)
        .bind(&preview)
        .bind(category_id)
        .bind(current_version)
        .bind(status)
        .bind(favorite)
        .bind(trashed_at)
        .bind(updated_at)
        .bind(server_rev)
        .execute(&mut **transaction)
        .await?;
        ctx.affected_prompts.insert(id);
        ctx.mark_applied();
    } else {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO prompt
                (uuid, sync_id, category_id, current_version_number, title,
                 body_preview, status, is_favorite, use_count, created_at,
                 updated_at, trashed_at, rev, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9, ?10, ?11, ?12, NULL)
             RETURNING id",
        )
        .bind(uuid::Uuid::now_v7().to_string())
        .bind(sync_id)
        .bind(category_id)
        .bind(current_version)
        .bind(&payload.title)
        .bind(&preview)
        .bind(status)
        .bind(favorite)
        .bind(&payload.created_at)
        .bind(updated_at)
        .bind(trashed_at)
        .bind(server_rev)
        .fetch_one(&mut **transaction)
        .await?;
        ctx.affected_prompts.insert(id);
        ctx.mark_applied();
    }
    Ok(())
}

// ── Versiones ────────────────────────────────────────────────────────────────

/// Garantiza una fila `prompt` para una versión que llega antes que su prompt:
/// crea un stub mínimo con los datos de la versión. El prompt real (si llega
/// después) actualiza el resto de metadatos.
async fn ensure_prompt_for_version(
    transaction: &mut Transaction<'_, Sqlite>,
    prompt_sync_id: &str,
    version: &VersionPayload,
    ctx: &mut ApplyContext,
    server_rev: i64,
) -> Result<i64, StorageError> {
    let existing: Option<i64> = sqlx::query_scalar("SELECT id FROM prompt WHERE sync_id = ?1")
        .bind(prompt_sync_id)
        .fetch_optional(&mut **transaction)
        .await?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let preview = preview_of(&version.body);
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO prompt
            (uuid, sync_id, category_id, current_version_number, title,
             body_preview, status, is_favorite, use_count, created_at,
             updated_at, trashed_at, rev, deleted_at)
         VALUES (?1, ?2, NULL, ?3, ?4, ?5, 'active', 0, 0, ?6, ?6, NULL, ?7, NULL)
         RETURNING id",
    )
    .bind(uuid::Uuid::now_v7().to_string())
    .bind(prompt_sync_id)
    .bind(version.version_number)
    .bind(&version.title)
    .bind(&preview)
    .bind(&version.created_at)
    .bind(server_rev)
    .fetch_one(&mut **transaction)
    .await?;
    ctx.affected_prompts.insert(id);
    Ok(id)
}

async fn apply_versions(
    transaction: &mut Transaction<'_, Sqlite>,
    changes: &[&RemoteSyncChange],
    ctx: &mut ApplyContext,
) -> Result<(), StorageError> {
    for change in changes {
        if let Some(deleted_at) = change.deleted_at.as_deref() {
            let row = sqlx::query("SELECT prompt_id FROM prompt_version WHERE sync_id = ?1")
                .bind(&change.sync_id)
                .fetch_optional(&mut **transaction)
                .await?;
            if let Some(row) = row {
                let prompt_id: i64 = row.get("prompt_id");
                sqlx::query(
                    "UPDATE prompt_version
                     SET deleted_at = ?2, rev = MAX(rev, ?3)
                     WHERE sync_id = ?1",
                )
                .bind(&change.sync_id)
                .bind(deleted_at)
                .bind(change.server_rev.max(1))
                .execute(&mut **transaction)
                .await?;
                ctx.affected_prompts.insert(prompt_id);
                ctx.mark_applied();
            } else {
                ctx.mark_skipped();
            }
            continue;
        }
        let Some(payload) = parse_version(&change.payload) else {
            ctx.mark_skipped();
            continue;
        };
        let server_rev = change.server_rev.max(1);
        let prompt_id = ensure_prompt_for_version(
            transaction,
            &payload.prompt_sync_id,
            &payload,
            ctx,
            server_rev,
        )
        .await?;

        let existing: Option<i64> =
            sqlx::query_scalar("SELECT id FROM prompt_version WHERE sync_id = ?1")
                .bind(&change.sync_id)
                .fetch_optional(&mut **transaction)
                .await?;
        if existing.is_some() {
            // Las versiones son inmutables: si el sync_id ya existe no se
            // sobrescribe el contenido local.
            ctx.mark_skipped();
            continue;
        }

        let collision: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM prompt_version
             WHERE prompt_id = ?1 AND version_number = ?2
             LIMIT 1",
        )
        .bind(prompt_id)
        .bind(payload.version_number)
        .fetch_optional(&mut **transaction)
        .await?;
        if collision.is_some() {
            ctx.mark_skipped();
            continue;
        }

        let body_size = payload
            .body_size
            .unwrap_or_else(|| i64::try_from(payload.body.len()).unwrap_or(i64::MAX))
            .max(1);
        let token_estimate_value = payload
            .token_estimate
            .unwrap_or_else(|| token_estimate(body_size));
        let change_kind = payload.change_kind.as_deref().unwrap_or("edit");
        sqlx::query(
            "INSERT INTO prompt_version
                (prompt_id, sync_id, version_number, title, body, body_size,
                 token_estimate, change_kind, editor_note, created_at, rev, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, NULL)",
        )
        .bind(prompt_id)
        .bind(&change.sync_id)
        .bind(payload.version_number)
        .bind(&payload.title)
        .bind(&payload.body)
        .bind(body_size)
        .bind(token_estimate_value)
        .bind(change_kind)
        .bind(payload.editor_note.as_deref())
        .bind(&payload.created_at)
        .bind(server_rev)
        .execute(&mut **transaction)
        .await?;

        let prompt_row =
            sqlx::query("SELECT current_version_number, deleted_at FROM prompt WHERE id = ?1")
                .bind(prompt_id)
                .fetch_optional(&mut **transaction)
                .await?;
        if let Some(row) = prompt_row {
            let current: i64 = row.get("current_version_number");
            let prompt_deleted: Option<String> = row.get("deleted_at");
            if prompt_deleted.is_none() && payload.version_number >= current {
                let preview = preview_of(&payload.body);
                sqlx::query(
                    "UPDATE prompt
                     SET title = ?2, body_preview = ?3, current_version_number = ?4
                     WHERE id = ?1",
                )
                .bind(prompt_id)
                .bind(&payload.title)
                .bind(&preview)
                .bind(payload.version_number)
                .execute(&mut **transaction)
                .await?;
            }
        }

        ctx.affected_prompts.insert(prompt_id);
        ctx.mark_applied();
    }
    Ok(())
}

// ── Relaciones prompt_tag ────────────────────────────────────────────────────

async fn apply_prompt_tags(
    transaction: &mut Transaction<'_, Sqlite>,
    changes: &[&RemoteSyncChange],
    ctx: &mut ApplyContext,
) -> Result<(), StorageError> {
    for change in changes {
        if let Some(deleted_at) = change.deleted_at.as_deref() {
            let row = sqlx::query("SELECT prompt_id FROM prompt_tag WHERE sync_id = ?1")
                .bind(&change.sync_id)
                .fetch_optional(&mut **transaction)
                .await?;
            if let Some(row) = row {
                let prompt_id: i64 = row.get("prompt_id");
                sqlx::query(
                    "UPDATE prompt_tag
                     SET deleted_at = ?2, rev = MAX(rev, ?3)
                     WHERE sync_id = ?1",
                )
                .bind(&change.sync_id)
                .bind(deleted_at)
                .bind(change.server_rev.max(1))
                .execute(&mut **transaction)
                .await?;
                ctx.affected_prompts.insert(prompt_id);
                ctx.mark_applied();
            } else {
                ctx.mark_skipped();
            }
            continue;
        }

        let Some(payload) = parse_prompt_tag(&change.payload) else {
            ctx.mark_skipped();
            continue;
        };
        let prompt_id: Option<i64> =
            sqlx::query_scalar("SELECT id FROM prompt WHERE sync_id = ?1 AND deleted_at IS NULL")
                .bind(&payload.prompt_sync_id)
                .fetch_optional(&mut **transaction)
                .await?;
        let Some(prompt_id) = prompt_id else {
            ctx.mark_skipped();
            continue;
        };
        let tag_id: Option<i64> =
            sqlx::query_scalar("SELECT id FROM tag WHERE sync_id = ?1 AND deleted_at IS NULL")
                .bind(&payload.tag_sync_id)
                .fetch_optional(&mut **transaction)
                .await?;
        let Some(tag_id) = tag_id else {
            ctx.mark_skipped();
            continue;
        };

        let existing = sqlx::query("SELECT prompt_id, tag_id FROM prompt_tag WHERE sync_id = ?1")
            .bind(&change.sync_id)
            .fetch_optional(&mut **transaction)
            .await?;
        let server_rev = change.server_rev.max(1);
        if let Some(row) = existing {
            let existing_prompt: i64 = row.get("prompt_id");
            let existing_tag: i64 = row.get("tag_id");
            if existing_prompt != prompt_id || existing_tag != tag_id {
                ctx.mark_skipped();
                continue;
            }
            sqlx::query(
                "UPDATE prompt_tag
                 SET deleted_at = NULL, assigned_at = ?2, rev = MAX(rev, ?3)
                 WHERE sync_id = ?1",
            )
            .bind(&change.sync_id)
            .bind(&payload.assigned_at)
            .bind(server_rev)
            .execute(&mut **transaction)
            .await?;
            ctx.affected_prompts.insert(prompt_id);
            ctx.mark_applied();
            continue;
        }

        // Misma pareja (prompt, tag) con otro sync_id: identidad local
        // distinta, se preserva la fila local.
        let natural_key: Option<String> = sqlx::query_scalar(
            "SELECT sync_id FROM prompt_tag WHERE prompt_id = ?1 AND tag_id = ?2",
        )
        .bind(prompt_id)
        .bind(tag_id)
        .fetch_optional(&mut **transaction)
        .await?;
        if natural_key.is_some() {
            ctx.mark_skipped();
            continue;
        }

        sqlx::query(
            "INSERT INTO prompt_tag
                (prompt_id, tag_id, sync_id, rev, assigned_at, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
        )
        .bind(prompt_id)
        .bind(tag_id)
        .bind(&change.sync_id)
        .bind(server_rev)
        .bind(&payload.assigned_at)
        .execute(&mut **transaction)
        .await?;
        ctx.affected_prompts.insert(prompt_id);
        ctx.mark_applied();
    }
    Ok(())
}

// ── Derivados: prompts afectados y FTS ───────────────────────────────────────

async fn collect_prompts_for_categories(
    transaction: &mut Transaction<'_, Sqlite>,
    categories: &HashSet<i64>,
    ctx: &mut ApplyContext,
) -> Result<(), StorageError> {
    if categories.is_empty() {
        return Ok(());
    }
    let rows = sqlx::query("SELECT id, category_id FROM prompt")
        .fetch_all(&mut **transaction)
        .await?;
    for row in rows {
        let category_id: Option<i64> = row.get("category_id");
        if let Some(category_id) = category_id {
            if categories.contains(&category_id) {
                let id: i64 = row.get("id");
                ctx.affected_prompts.insert(id);
            }
        }
    }
    Ok(())
}

async fn collect_prompts_for_tags(
    transaction: &mut Transaction<'_, Sqlite>,
    tags: &HashSet<i64>,
    ctx: &mut ApplyContext,
) -> Result<(), StorageError> {
    if tags.is_empty() {
        return Ok(());
    }
    let rows = sqlx::query("SELECT prompt_id, tag_id FROM prompt_tag")
        .fetch_all(&mut **transaction)
        .await?;
    for row in rows {
        let tag_id: i64 = row.get("tag_id");
        if tags.contains(&tag_id) {
            let prompt_id: i64 = row.get("prompt_id");
            ctx.affected_prompts.insert(prompt_id);
        }
    }
    Ok(())
}

async fn reindex_prompts(
    transaction: &mut Transaction<'_, Sqlite>,
    prompts: &HashSet<i64>,
) -> Result<(), StorageError> {
    let fts = SqliteFtsIndex;
    for prompt_id in prompts {
        let prompt_id = *prompt_id;
        let row = sqlx::query(
            "SELECT title, body_preview, category_id, deleted_at FROM prompt WHERE id = ?1",
        )
        .bind(prompt_id)
        .fetch_optional(&mut **transaction)
        .await?;
        let Some(row) = row else {
            fts.delete_prompt(transaction, prompt_id).await?;
            continue;
        };
        let deleted_at: Option<String> = row.get("deleted_at");
        if deleted_at.is_some() {
            fts.delete_prompt(transaction, prompt_id).await?;
            continue;
        }
        let title: String = row.get("title");
        let preview: String = row.get("body_preview");
        let current_body: Option<String> = sqlx::query_scalar(
            "SELECT v.body
             FROM prompt_version v
             JOIN prompt p
               ON p.id = v.prompt_id AND v.version_number = p.current_version_number
             WHERE p.id = ?1 AND v.deleted_at IS NULL",
        )
        .bind(prompt_id)
        .fetch_optional(&mut **transaction)
        .await?;
        let body = current_body.unwrap_or(preview);

        let tag_names: Vec<String> = sqlx::query_scalar(
            "SELECT t.name
             FROM tag t
             JOIN prompt_tag pt ON pt.tag_id = t.id
             WHERE pt.prompt_id = ?1 AND pt.deleted_at IS NULL
             ORDER BY t.name COLLATE NOCASE ASC",
        )
        .bind(prompt_id)
        .fetch_all(&mut **transaction)
        .await?;
        let tags_csv = tag_names.join(", ");

        let category_id: Option<i64> = row.get("category_id");
        let category_name: Option<String> = match category_id {
            Some(category_id) => {
                sqlx::query_scalar("SELECT name FROM category WHERE id = ?1 AND deleted_at IS NULL")
                    .bind(category_id)
                    .fetch_optional(&mut **transaction)
                    .await?
            }
            None => None,
        };

        let record = FtsRecord {
            prompt_id,
            title: &title,
            body: &body,
            tags: &tags_csv,
            category: category_name.as_deref().unwrap_or(""),
        };
        fts.reindex_prompt(transaction, record).await?;
    }
    Ok(())
}
