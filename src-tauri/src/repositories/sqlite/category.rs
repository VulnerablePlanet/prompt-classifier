//! Escritura y lectura del árbol de `category` sobre SQLite (RF-03, D-10).

use async_trait::async_trait;
use sqlx::{Row, Sqlite, Transaction};

use crate::repositories::{CategoryRecord, CategoryRepo, NewCategoryRecord, StorageError};

#[derive(Debug, Default, Clone, Copy)]
pub struct SqliteCategoryRepo;

#[async_trait]
impl CategoryRepo for SqliteCategoryRepo {
    async fn create_category(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        record: &NewCategoryRecord,
    ) -> Result<i64, StorageError> {
        // `parent_id` NULL solo en la raíz del árbol.
        let parent: Option<i64> = record.parent_id;
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO category
                (uuid, sync_id, parent_id, name, slug, path, sort_order, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)
             RETURNING id",
        )
        .bind(&record.uuid)
        .bind(&record.sync_id)
        .bind(parent)
        .bind(&record.name)
        .bind(&record.slug)
        .bind(&record.path)
        .bind(record.sort_order)
        .bind(&record.created_at)
        .fetch_one(&mut **transaction)
        .await?;
        Ok(id)
    }

    async fn list_categories(
        &self,
        pool: &sqlx::SqlitePool,
    ) -> Result<Vec<CategoryRecord>, StorageError> {
        let rows = sqlx::query(
            "SELECT id, uuid, sync_id, rev, name, slug, parent_id, path, sort_order,
                    created_at, updated_at
             FROM category
             WHERE deleted_at IS NULL
             ORDER BY path ASC, sort_order ASC",
        )
        .fetch_all(pool)
        .await?;

        let categories = rows.into_iter().map(map_category_row).collect();

        Ok(categories)
    }

    async fn find_by_name(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        parent_id: Option<i64>,
        name: &str,
    ) -> Result<Option<i64>, StorageError> {
        // RN-10: la unicidad es por (parent_id, name). La columna es `COLLATE
        // NOCASE`, así que alcanza con comparar por nombre.
        let id: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM category
                 WHERE parent_id IS ?1 AND name = ?2 AND deleted_at IS NULL",
        )
        .bind(parent_id)
        .bind(name)
        .fetch_optional(&mut **transaction)
        .await?;
        Ok(id)
    }

    async fn update_path(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        id: i64,
        path: &str,
        now: &str,
    ) -> Result<(), StorageError> {
        sqlx::query("UPDATE category SET path = ?2, updated_at = ?3 WHERE id = ?1")
            .bind(id)
            .bind(path)
            .bind(now)
            .execute(&mut **transaction)
            .await?;
        Ok(())
    }

    async fn find_by_id(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        id: i64,
    ) -> Result<Option<CategoryRecord>, StorageError> {
        let row = sqlx::query(
            "SELECT id, uuid, sync_id, rev, name, slug, parent_id, path, sort_order,
                    created_at, updated_at
             FROM category
             WHERE id = ?1 AND deleted_at IS NULL",
        )
        .bind(id)
        .fetch_optional(&mut **transaction)
        .await?;

        Ok(row.map(map_category_row))
    }
}

fn map_category_row(row: sqlx::sqlite::SqliteRow) -> CategoryRecord {
    CategoryRecord {
        id: row.get("id"),
        uuid: row.get("uuid"),
        sync_id: row.get("sync_id"),
        rev: row.get("rev"),
        name: row.get("name"),
        slug: row.get("slug"),
        parent_id: row.get("parent_id"),
        path: row.get("path"),
        sort_order: row.get("sort_order"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    }
}
