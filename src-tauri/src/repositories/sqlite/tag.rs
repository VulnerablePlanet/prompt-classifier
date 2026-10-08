//! Escritura y lectura del vocabulario de `tag` sobre SQLite (RF-04).

use async_trait::async_trait;
use sqlx::{Row, Sqlite, Transaction};

use crate::repositories::{NewTagRecord, ResolvedTag, StorageError, TagRecord, TagRepo};

#[derive(Debug, Default, Clone, Copy)]
pub struct SqliteTagRepo;

#[async_trait]
impl TagRepo for SqliteTagRepo {
    async fn resolve_tags(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        names: &[String],
        now: &str,
    ) -> Result<Vec<ResolvedTag>, StorageError> {
        let mut resolved = Vec::with_capacity(names.len());

        for name in names {
            // La columna `tag.name` ya es `COLLATE NOCASE` (RN-09), así que la
            // comparación por nombre ignora la capitalización.
            let existing: Option<(i64, String, String)> = sqlx::query_as(
                "SELECT id, name, slug FROM tag WHERE name = ?1 AND status = 'active'",
            )
            .bind(name)
            .fetch_optional(&mut **transaction)
            .await?;

            let tag = match existing {
                Some((id, canonical_name, slug)) => ResolvedTag {
                    id,
                    name: canonical_name,
                    slug,
                    created_now: false,
                },
                None => {
                    let record = NewTagRecord {
                        uuid: uuid::Uuid::now_v7().to_string(),
                        name: name.clone(),
                        slug: crate::domain::tag::slugify(name),
                        created_at: now.to_string(),
                    };
                    let id = insert_tag(transaction, &record).await?;
                    ResolvedTag {
                        id,
                        name: record.name,
                        slug: record.slug,
                        created_now: true,
                    }
                }
            };
            resolved.push(tag);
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
        let placeholders = std::iter::repeat("?")
            .take(tag_ids.len())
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

    async fn list_tags(&self, pool: &sqlx::SqlitePool) -> Result<Vec<TagRecord>, StorageError> {
        let rows = sqlx::query(
            "SELECT id, uuid, name, slug, color, usage_count, status
             FROM tag
             WHERE status = 'active'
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

/// Inserta una fila de `tag` y devuelve su id.
async fn insert_tag(
    transaction: &mut Transaction<'_, Sqlite>,
    record: &NewTagRecord,
) -> Result<i64, StorageError> {
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO tag (uuid, name, slug, color, usage_count, status, created_at, updated_at)
         VALUES (?1, ?2, ?3, NULL, 0, 'active', ?4, ?4)
         RETURNING id",
    )
    .bind(&record.uuid)
    .bind(&record.name)
    .bind(&record.slug)
    .bind(&record.created_at)
    .fetch_one(&mut **transaction)
    .await?;
    Ok(id)
}
