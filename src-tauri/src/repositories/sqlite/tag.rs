//! Escritura y lectura del vocabulario de `tag` sobre SQLite (RF-04).

use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use sqlx::{Row, Sqlite, Transaction};

use crate::domain::sync::new_ulid;
use crate::repositories::{
    NewTagRecord, PromptTagLink, ResolvedTag, StorageError, TagRecord, TagRepo, TagSyncChanges,
};

#[derive(Debug, Default, Clone, Copy)]
pub struct SqliteTagRepo;

/// Fila de `tag` leída durante la resolución de nombres.
#[derive(Debug, Clone)]
struct TagRow {
    id: i64,
    sync_id: String,
    rev: i64,
    name: String,
    slug: String,
    created_at: String,
    updated_at: String,
}

#[async_trait]
impl TagRepo for SqliteTagRepo {
    async fn resolve_tags(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        names: &[String],
        now: &str,
    ) -> Result<Vec<ResolvedTag>, StorageError> {
        if names.is_empty() {
            return Ok(Vec::new());
        }

        let pedidos: Vec<&str> = names.iter().map(String::as_str).collect();

        // `tag.name` es UNIQUE en TODOS los estados: un tag en papelera con el
        // mismo nombre haría chocar el INSERT de abajo y el guardado fallaría
        // siempre. Usarlo de nuevo lo devuelve al vocabulario activo.
        let reactivados = reactivate_trashed(transaction, &pedidos, now).await?;

        // Una sola lectura para TODOS los nombres (D-34, mismo criterio que
        // `bump_usage`): antes era un SELECT por tag, hasta 32 round-trips
        // dentro de la transacción de guardado.
        let existentes = select_by_names(transaction, &pedidos).await?;

        let faltantes: Vec<&str> = pedidos
            .iter()
            .copied()
            .filter(|name| !existentes.contains_key(&clave(name)))
            .collect();

        let mut creados: HashMap<String, TagRow> = HashMap::new();
        if !faltantes.is_empty() {
            insert_tags(transaction, &faltantes, now).await?;
            // Segunda lectura solo si hubo que crear filas: los ids salen de la
            // base, no del orden de retorno de un `RETURNING` multi-fila, que
            // SQLite no garantiza.
            creados = select_by_names(transaction, &faltantes).await?;
        }

        let mut resolved = Vec::with_capacity(pedidos.len());
        for name in pedidos {
            let key = clave(name);
            let (fila, created_now) = match existentes.get(&key) {
                Some(fila) => (fila, false),
                None => (
                    creados
                        .get(&key)
                        .ok_or_else(|| StorageError::TagMissing((*name).to_string()))?,
                    true,
                ),
            };
            resolved.push(ResolvedTag {
                id: fila.id,
                sync_id: fila.sync_id.clone(),
                rev: fila.rev,
                name: fila.name.clone(),
                slug: fila.slug.clone(),
                created_at: fila.created_at.clone(),
                updated_at: fila.updated_at.clone(),
                created_now,
                reactivated: reactivados.contains(&key),
            });
        }

        Ok(resolved)
    }

    async fn bump_usage(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        tag_ids: &[i64],
    ) -> Result<(), StorageError> {
        if tag_ids.is_empty() {
            return Ok(());
        }
        // Una sola actualización con la lista de ids; SQLite soporta `IN (...)`.
        let placeholders = std::iter::repeat_n("?", tag_ids.len())
            .collect::<Vec<_>>()
            .join(", ");
        let sql =
            format!("UPDATE tag SET usage_count = usage_count + 1 WHERE id IN ({placeholders})");
        let mut query = sqlx::query(&sql);
        for id in tag_ids {
            query = query.bind(id);
        }
        query.execute(&mut **transaction).await?;
        Ok(())
    }

    async fn attach_tags(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        prompt_id: i64,
        tag_ids: &[i64],
        now: &str,
    ) -> Result<Vec<PromptTagLink>, StorageError> {
        if tag_ids.is_empty() {
            return Ok(Vec::new());
        }

        let filas = std::iter::repeat_n("(?, ?, ?, ?)", tag_ids.len())
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!(
            "INSERT INTO prompt_tag (prompt_id, tag_id, sync_id, assigned_at)
             VALUES {filas}
             ON CONFLICT (prompt_id, tag_id) DO UPDATE
               SET deleted_at = NULL,
                   rev = prompt_tag.rev + 1,
                   assigned_at = excluded.assigned_at
             WHERE prompt_tag.deleted_at IS NOT NULL"
        );

        let mut query = sqlx::query(&sql);
        for tag_id in tag_ids {
            query = query
                .bind(prompt_id)
                .bind(tag_id)
                .bind(new_ulid())
                .bind(now);
        }
        query.execute(&mut **transaction).await?;

        self.bump_usage(transaction, tag_ids).await?;

        // Se leen los enlaces efectivamente presentes (incluye los revividos
        // por `ON CONFLICT DO UPDATE`) para encolar su sync.
        query_links_for_tags(transaction, prompt_id, tag_ids).await
    }

    async fn replace_prompt_tags(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        prompt_id: i64,
        new_tag_ids: &[i64],
        now: &str,
    ) -> Result<TagSyncChanges, StorageError> {
        let existing = query_links_for_prompt(transaction, prompt_id).await?;
        let existing_ids: Vec<i64> = existing.iter().map(|link| link.tag_id).collect();

        let removed: Vec<PromptTagLink> = existing
            .into_iter()
            .filter(|link| !new_tag_ids.contains(&link.tag_id))
            .collect();

        let added_ids: Vec<i64> = new_tag_ids
            .iter()
            .copied()
            .filter(|id| !existing_ids.contains(id))
            .collect();

        if !removed.is_empty() {
            let removed_ids: Vec<i64> = removed.iter().map(|link| link.tag_id).collect();
            delete_prompt_tags(transaction, prompt_id, &removed_ids, now).await?;
            decrement_usage(transaction, &removed_ids).await?;
        }

        let added = self
            .attach_tags(transaction, prompt_id, &added_ids, now)
            .await?;

        Ok(TagSyncChanges { added, removed })
    }

    async fn decrement_usage_for_prompt(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        prompt_id: i64,
    ) -> Result<(), StorageError> {
        let existing: Vec<i64> = sqlx::query_scalar(
            "SELECT tag_id FROM prompt_tag WHERE prompt_id = ?1 AND deleted_at IS NULL",
        )
        .bind(prompt_id)
        .fetch_all(&mut **transaction)
        .await?;
        decrement_usage(transaction, &existing).await
    }

    async fn list_tags(&self, pool: &sqlx::SqlitePool) -> Result<Vec<TagRecord>, StorageError> {
        let rows = sqlx::query(
            "SELECT id, uuid, name, slug, color, usage_count, status
             FROM tag
             WHERE status = 'active' AND deleted_at IS NULL
             ORDER BY usage_count DESC, name ASC",
        )
        .fetch_all(pool)
        .await?;

        let tags = rows
            .into_iter()
            .map(|row| TagRecord {
                id: row.get("id"),
                uuid: row.get("uuid"),
                name: row.get("name"),
                slug: row.get("slug"),
                color: row.get("color"),
                usage_count: row.get("usage_count"),
                status: row.get("status"),
            })
            .collect();

        Ok(tags)
    }
}

/// Clave de comparación para el mapa en memoria.
///
/// Usa plegado ASCII porque es exactamente lo que hace `COLLATE NOCASE` de
/// SQLite (RN-09): si usáramos `to_lowercase()` Unicode, dos nombres que SQLite
/// considera distintos podrían colisionar en el mapa.
fn clave(name: &str) -> String {
    name.to_ascii_lowercase()
}

/// Lee todas las filas activas que casen con `names`, en UNA consulta.
///
/// La comparación la hace SQLite con `COLLATE NOCASE`; el mapa solo sirve para
/// casar cada fila devuelta con el nombre pedido.
async fn select_by_names(
    transaction: &mut Transaction<'_, Sqlite>,
    names: &[&str],
) -> Result<HashMap<String, TagRow>, StorageError> {
    let placeholders = std::iter::repeat_n("?", names.len())
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "SELECT id, sync_id, rev, name, slug, created_at, updated_at
         FROM tag
         WHERE status = 'active' AND deleted_at IS NULL AND name IN ({placeholders})"
    );

    let mut query = sqlx::query(&sql);
    for name in names {
        query = query.bind(name);
    }

    let rows = query.fetch_all(&mut **transaction).await?;
    let mut map = HashMap::with_capacity(rows.len());
    for row in rows {
        let name: String = row.get("name");
        map.insert(
            clave(&name),
            TagRow {
                id: row.get("id"),
                sync_id: row.get("sync_id"),
                rev: row.get("rev"),
                name,
                slug: row.get("slug"),
                created_at: row.get("created_at"),
                updated_at: row.get("updated_at"),
            },
        );
    }
    Ok(map)
}

/// Devuelve a `active` los tags en papelera que casen con `names` (RN-09),
/// incrementando `rev` para que el cambio se propague en sync (D-42).
async fn reactivate_trashed(
    transaction: &mut Transaction<'_, Sqlite>,
    names: &[&str],
    now: &str,
) -> Result<HashSet<String>, StorageError> {
    let placeholders = std::iter::repeat_n("?", names.len())
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "UPDATE tag
         SET status = 'active', deleted_at = NULL, rev = rev + 1, updated_at = ?
         WHERE (status = 'trashed' OR deleted_at IS NOT NULL)
           AND name IN ({placeholders})
         RETURNING name"
    );

    let mut query = sqlx::query_scalar::<_, String>(&sql).bind(now);
    for name in names {
        query = query.bind(*name);
    }
    let reactivated: Vec<String> = query.fetch_all(&mut **transaction).await?;
    Ok(reactivated.into_iter().map(|name| clave(&name)).collect())
}

/// Inserta todas las filas nuevas en UNA sentencia multi-fila.
///
/// Se llama solo con nombres que la lectura previa confirmó ausentes, así que
/// no puede chocar con la unicidad de `tag.name`. Los ids se recuperan con la
/// lectura posterior, no con `RETURNING`: el orden de las filas devueltas por
/// un `RETURNING` multi-fila no está garantizado por SQLite.
async fn insert_tags(
    transaction: &mut Transaction<'_, Sqlite>,
    names: &[&str],
    now: &str,
) -> Result<(), StorageError> {
    let records: Vec<NewTagRecord> = names
        .iter()
        .map(|name| NewTagRecord {
            uuid: uuid::Uuid::now_v7().to_string(),
            sync_id: new_ulid(),
            name: (*name).to_string(),
            slug: crate::domain::tag::slugify(name),
            created_at: now.to_string(),
        })
        .collect();

    // 6 `?` por fila: uuid, sync_id, name, slug, created_at, updated_at.
    let filas = std::iter::repeat_n("(?, ?, ?, ?, NULL, 0, 'active', ?, ?)", records.len())
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "INSERT INTO tag
            (uuid, sync_id, name, slug, color, usage_count, status, created_at, updated_at)
         VALUES {filas}"
    );

    let mut query = sqlx::query(&sql);
    for record in &records {
        query = query
            .bind(&record.uuid)
            .bind(&record.sync_id)
            .bind(&record.name)
            .bind(&record.slug)
            .bind(&record.created_at)
            .bind(&record.created_at);
    }

    query.execute(&mut **transaction).await?;
    Ok(())
}

/// Enlaces activos de un prompt con los tags que casan con `tag_ids`.
async fn query_links_for_tags(
    transaction: &mut Transaction<'_, Sqlite>,
    prompt_id: i64,
    tag_ids: &[i64],
) -> Result<Vec<PromptTagLink>, StorageError> {
    if tag_ids.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = std::iter::repeat_n("?", tag_ids.len())
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "SELECT pt.sync_id, pt.rev, pt.prompt_id, pt.tag_id, t.sync_id AS tag_sync_id, pt.assigned_at
         FROM prompt_tag pt
         JOIN tag t ON t.id = pt.tag_id
         WHERE pt.prompt_id = ?
           AND pt.tag_id IN ({placeholders})
           AND pt.deleted_at IS NULL
         ORDER BY pt.tag_id ASC"
    );
    let mut query = sqlx::query(&sql).bind(prompt_id);
    for tag_id in tag_ids {
        query = query.bind(*tag_id);
    }
    let rows = query.fetch_all(&mut **transaction).await?;
    Ok(rows
        .into_iter()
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

/// Enlaces activos de un prompt, con el `sync_id` de su tag.
async fn query_links_for_prompt(
    transaction: &mut Transaction<'_, Sqlite>,
    prompt_id: i64,
) -> Result<Vec<PromptTagLink>, StorageError> {
    let rows = sqlx::query(
        "SELECT pt.sync_id, pt.rev, pt.prompt_id, pt.tag_id, t.sync_id AS tag_sync_id, pt.assigned_at
         FROM prompt_tag pt
         JOIN tag t ON t.id = pt.tag_id
         WHERE pt.prompt_id = ?1 AND pt.deleted_at IS NULL
         ORDER BY pt.tag_id ASC",
    )
    .bind(prompt_id)
    .fetch_all(&mut **transaction)
    .await?;
    Ok(rows
        .into_iter()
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

async fn delete_prompt_tags(
    transaction: &mut Transaction<'_, Sqlite>,
    prompt_id: i64,
    tag_ids: &[i64],
    now: &str,
) -> Result<(), StorageError> {
    let placeholders = std::iter::repeat_n("?", tag_ids.len())
        .collect::<Vec<_>>()
        .join(", ");
    // Soft delete: conserva `sync_id` y `rev` para que re-añadir el tag
    // reactive el MISMO enlace (identidad global estable, D-42.1).
    let sql = format!(
        "UPDATE prompt_tag SET deleted_at = ?, rev = rev + 1
         WHERE prompt_id = ? AND tag_id IN ({placeholders}) AND deleted_at IS NULL"
    );
    let mut query = sqlx::query(&sql).bind(now).bind(prompt_id);
    for id in tag_ids {
        query = query.bind(id);
    }
    query.execute(&mut **transaction).await?;
    Ok(())
}

async fn decrement_usage(
    transaction: &mut Transaction<'_, Sqlite>,
    tag_ids: &[i64],
) -> Result<(), StorageError> {
    if tag_ids.is_empty() {
        return Ok(());
    }
    let placeholders = std::iter::repeat_n("?", tag_ids.len())
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "UPDATE tag SET usage_count = MAX(usage_count - 1, 0) WHERE id IN ({placeholders})"
    );
    let mut query = sqlx::query(&sql);
    for id in tag_ids {
        query = query.bind(id);
    }
    query.execute(&mut **transaction).await?;
    Ok(())
}
