//! Servicio de aplicación del árbol de categorías (RF-03, RN-10).
//!
//! El servicio es el dueño de la transacción y de las reglas de negocio; los
//! repositorios solo persisten (D-15/D-17).

use std::sync::Arc;

use crate::domain::sync::{new_ulid, SyncEntityType};
use crate::dto::{CategoryDto, CreateCategoryInput};
use crate::errors::AppError;
use crate::infrastructure::clock::Clock;
use crate::infrastructure::db::Database;
use crate::repositories::sqlite::{SqliteCategoryRepo, SqliteOutboxRepo};
use crate::repositories::{CategoryRepo, NewCategoryRecord, OutboxRepo};
use crate::services::sync::{enqueue_payload, CategorySyncPayload, SyncOp};

/// Writer + reader del árbol de categorías.
#[derive(Clone)]
pub struct CategoryService {
    db: Database,
    clock: Arc<dyn Clock>,
    categories: Arc<dyn CategoryRepo>,
    outbox: Arc<dyn OutboxRepo>,
}

impl CategoryService {
    #[must_use]
    pub fn new(db: Database, clock: Arc<dyn Clock>) -> Self {
        Self {
            db,
            clock,
            categories: Arc::new(SqliteCategoryRepo),
            outbox: Arc::new(SqliteOutboxRepo),
        }
    }

    /// Crea una categoría hija de `parent_id` (o raíz si es `None`).
    ///
    /// # Errors
    /// - [`AppError`] de validación si el nombre es inválido.
    /// - [`AppError`] `conflict` si ya existe un hermano con ese nombre (RN-10).
    /// - [`AppError`] `not_found` si el padre indicado no existe.
    pub async fn create(&self, input: CreateCategoryInput) -> Result<CategoryDto, AppError> {
        use crate::domain::category::validate_category_name;

        let name = input.name.trim();
        validate_category_name(name)?;

        // `BEGIN IMMEDIATE`: la comprobación de RN-10 y el INSERT quedan
        // serializados frente a otros escritores (sin TOCTOU ni BUSY_SNAPSHOT).
        let mut transaction = self.db.begin_write().await?;
        let now = self.clock.now_iso();

        // Resolver y validar el padre antes de escribir nada.
        let (parent_id, parent_path, parent_sync_id) = match input.parent_id.as_ref() {
            Some(raw) => {
                let parsed = parse_id(raw, "parentId")?;
                let parent = self
                    .categories
                    .find_by_id(&mut transaction, parsed)
                    .await?
                    .ok_or_else(|| {
                        AppError::not_found(
                            "category.parent.not_found",
                            format!("la categoría padre {parsed} no existe"),
                        )
                    })?;
                (Some(parsed), Some(parent.path), Some(parent.sync_id))
            }
            None => (None, None, None),
        };

        // RN-10: no pueden coexistir dos hermanos con el mismo nombre.
        if self
            .categories
            .find_by_name(&mut transaction, parent_id, name)
            .await?
            .is_some()
        {
            return Err(AppError::conflict(
                "category.duplicate",
                format!("ya existe una categoría llamada '{name}' en ese nivel"),
            ));
        }

        let parent_path = parent_path.as_deref();

        // El `path` incluye el propio id, que recién existe tras el INSERT.
        // D-10: TODA categoría lleva su id, raíces incluidas ('/1/', '/1/3/');
        // sin él, los hijos de raíces distintas serían indistinguibles.
        let id = self
            .categories
            .create_category(
                &mut transaction,
                &NewCategoryRecord {
                    uuid: uuid::Uuid::now_v7().to_string(),
                    sync_id: new_ulid(),
                    parent_id,
                    name: name.to_string(),
                    slug: crate::domain::tag::slugify(name),
                    path: String::new(),
                    sort_order: 0,
                    created_at: now.clone(),
                },
            )
            .await?;

        let path = crate::domain::category::child_path(parent_path.unwrap_or("/"), id);
        self.categories
            .update_path(&mut transaction, id, &path, &now)
            .await?;

        // Se lee el registro dentro de la misma tx: no hay segunda transacción
        // y el commit solo ocurre si todo está consistente.
        let record = self
            .categories
            .find_by_id(&mut transaction, id)
            .await?
            .ok_or_else(|| {
                AppError::storage(
                    "category.insert.vanished",
                    "la categoría recién creada no se encuentra",
                )
            })?;

        // D-42: la categoría nace con rev 1 y su operación se encola en la
        // misma transacción que la crea.
        let payload = CategorySyncPayload {
            name: &record.name,
            slug: &record.slug,
            parent_sync_id: parent_sync_id.as_deref(),
            path: &record.path,
            sort_order: record.sort_order,
            created_at: &record.created_at,
            updated_at: &record.updated_at,
        };
        enqueue_payload(
            &self.outbox,
            &mut transaction,
            &SyncOp {
                entity: SyncEntityType::Category,
                entity_sync_id: &record.sync_id,
                rev: record.rev,
                deleted_at: None,
                now: &now,
            },
            &payload,
        )
        .await?;

        transaction.commit().await?;

        Ok(record.into())
    }

    /// Lista el árbol completo ordenado por camino (D-10).
    ///
    /// # Errors
    /// [`AppError`] si la lectura falla.
    pub async fn list(&self) -> Result<Vec<CategoryDto>, AppError> {
        let records = self.categories.list_categories(self.db.pool()).await?;
        Ok(records.into_iter().map(CategoryDto::from).collect())
    }
}

/// Convierte un [`crate::dto::IdString`] en `i64`.
///
/// # Errors
/// [`AppError`] de validación si el texto no es un entero.
fn parse_id(raw: &crate::dto::IdString, field: &'static str) -> Result<i64, AppError> {
    raw.0.parse::<i64>().map_err(|_| {
        AppError::validation(
            "category.id.invalid",
            format!("el id del campo {field} no es un número válido"),
            Some(field.to_string()),
        )
    })
}
