//! Escritura y lectura del vocabulario de `tag` sobre SQLite (RF-04).

use std::collections::HashMap;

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
        if names.is_empty() {
            return Ok(Vec::new());
        }

        let pedidos: Vec<&str> = names.iter().map(String::as_str).collect();

        // `tag.name` es UNIQUE en TODOS los estados: un tag en papelera con el
        // mismo nombre haría chocar el INSERT de abajo y el guardado fallaría
        // siempre. Usarlo de nuevo lo devuelve al vocabulario activo.
        reactivate_trashed(transaction, &pedidos, now).await?;

        // Una sola lectura para TODOS los nombres (D-34, mismo criterio que
        // `bump_usage`): antes era un SELECT por tag, hasta 32 round-trips
        // dentro de la transacción de guardado.
        let existentes = select_by_names(transaction, &pedidos).await?;

        let faltantes: Vec<&str> = pedidos
            .iter()
            .copied()
            .filter(|name| !existentes.contains_key(&clave(name)))
            .collect();

        let mut creados: HashMap<String, (i64, String, String)> = HashMap::new();
        if !faltantes.is_empty() {
            insert_tags(transaction, &faltantes, now).await?;
            // Segunda lectura solo si hubo que crear filas: los ids salen de la
            // base, no del orden de retorno de un `RETURNING` multi-fila, que
            // SQLite no garantiza.
            creados = select_by_names(transaction, &faltantes).await?;
        }

        let mut resolved = Vec::with_capacity(pedidos.len());
        for name in pedidos {
            let (fila, created_now) = match existentes.get(&clave(name)) {
                Some(fila) => (fila, false),
                None => (
                    creados
                        .get(&clave(name))
                        .ok_or_else(|| StorageError::TagMissing((*name).to_string()))?,
                    true,
                ),
            };
            resolved.push(ResolvedTag {
                id: fila.0,
                name: fila.1.clone(),
                slug: fila.2.clone(),
                created_now,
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

    async fn attach_tags(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        prompt_id: i64,
        tag_ids: &[i64],
        now: &str,
    ) -> Result<(), StorageError> {
        if tag_ids.is_empty() {
            return Ok(());
        }

        let filas = std::iter::repeat("(?, ?, ?)")
            .take(tag_ids.len())
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!(
            "INSERT INTO prompt_tag (prompt_id, tag_id, assigned_at)
             VALUES {filas}
             ON CONFLICT (prompt_id, tag_id) DO NOTHING"
        );

        let mut query = sqlx::query(&sql);
        for tag_id in tag_ids {
            query = query.bind(prompt_id).bind(tag_id).bind(now);
        }
        query.execute(&mut **transaction).await?;

        self.bump_usage(transaction, tag_ids).await?;
        Ok(())
    }

    async fn replace_prompt_tags(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        prompt_id: i64,
        new_tag_ids: &[i64],
        now: &str,
    ) -> Result<(), StorageError> {
        let existing: Vec<i64> =
            sqlx::query_scalar("SELECT tag_id FROM prompt_tag WHERE prompt_id = ?1")
                .bind(prompt_id)
                .fetch_all(&mut **transaction)
                .await?;

        let removed: Vec<i64> = existing
            .iter()
            .copied()
            .filter(|id| !new_tag_ids.contains(id))
            .collect();
        let added: Vec<i64> = new_tag_ids
            .iter()
            .copied()
            .filter(|id| !existing.contains(id))
            .collect();

        if !removed.is_empty() {
            delete_prompt_tags(transaction, prompt_id, &removed).await?;
            decrement_usage(transaction, &removed).await?;
        }

        self.attach_tags(transaction, prompt_id, &added, now)
            .await?;
        Ok(())
    }

    async fn decrement_usage_for_prompt(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        prompt_id: i64,
    ) -> Result<(), StorageError> {
        let existing: Vec<i64> =
            sqlx::query_scalar("SELECT tag_id FROM prompt_tag WHERE prompt_id = ?1")
                .bind(prompt_id)
                .fetch_all(&mut **transaction)
                .await?;
        decrement_usage(transaction, &existing).await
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
) -> Result<HashMap<String, (i64, String, String)>, StorageError> {
    let placeholders = std::iter::repeat("?")
        .take(names.len())
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "SELECT id, name, slug FROM tag
         WHERE status = 'active' AND name IN ({placeholders})"
    );

    let mut query = sqlx::query_as::<_, (i64, String, String)>(&sql);
    for name in names {
        query = query.bind(name);
    }

    let filas = query.fetch_all(&mut **transaction).await?;

    Ok(filas
        .into_iter()
        .map(|(id, name, slug)| (clave(&name), (id, name, slug)))
        .collect())
}

/// Devuelve a `active` los tags en papelera que casen con `names` (RN-09).
async fn reactivate_trashed(
    transaction: &mut Transaction<'_, Sqlite>,
    names: &[&str],
    now: &str,
) -> Result<(), StorageError> {
    let placeholders = std::iter::repeat("?")
        .take(names.len())
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "UPDATE tag SET status = 'active', updated_at = ?
         WHERE status = 'trashed' AND name IN ({placeholders})"
    );

    let mut query = sqlx::query(&sql).bind(now);
    for name in names {
        query = query.bind(*name);
    }
    query.execute(&mut **transaction).await?;
    Ok(())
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
            name: (*name).to_string(),
            slug: crate::domain::tag::slugify(name),
            created_at: now.to_string(),
        })
        .collect();

    // 5 `?` por fila: uuid, name, slug, created_at, updated_at. Los dos
    // últimos comparten valor, igual que en el INSERT de una sola fila.
    let filas = std::iter::repeat("(?, ?, ?, NULL, 0, 'active', ?, ?)")
        .take(records.len())
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "INSERT INTO tag (uuid, name, slug, color, usage_count, status, created_at, updated_at)
         VALUES {filas}"
    );

    let mut query = sqlx::query(&sql);
    for record in &records {
        query = query
            .bind(&record.uuid)
            .bind(&record.name)
            .bind(&record.slug)
            .bind(&record.created_at)
            .bind(&record.created_at);
    }

    query.execute(&mut **transaction).await?;
    Ok(())
}

async fn delete_prompt_tags(
    transaction: &mut Transaction<'_, Sqlite>,
    prompt_id: i64,
    tag_ids: &[i64],
) -> Result<(), StorageError> {
    let placeholders = std::iter::repeat("?")
        .take(tag_ids.len())
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!("DELETE FROM prompt_tag WHERE prompt_id = ? AND tag_id IN ({placeholders})");
    let mut query = sqlx::query(&sql).bind(prompt_id);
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
    let placeholders = std::iter::repeat("?")
        .take(tag_ids.len())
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
