//! Servicio de aplicación del vocabulario de tags (RF-04, RN-09).
//!
//! Por ahora es solo lectura: la escritura de tags vive en [`crate::services::PromptWriter`],
//! que los resuelve dentro de su propia transacción (D-33).

use std::sync::Arc;

use crate::dto::TagDto;
use crate::errors::AppError;
use crate::infrastructure::db::Database;
use crate::repositories::sqlite::SqliteTagRepo;
use crate::repositories::TagRepo;

/// Lector del vocabulario de tags.
#[derive(Clone)]
pub struct TagService {
    db: Database,
    tags: Arc<dyn TagRepo>,
}

impl TagService {
    #[must_use]
    pub fn new(db: Database) -> Self {
        Self {
            db,
            tags: Arc::new(SqliteTagRepo),
        }
    }

    /// Lista los tags activos ordenados por uso descendente (sugerencias).
    ///
    /// # Errors
    /// [`AppError`] `storage` si la lectura falla.
    pub async fn list(&self) -> Result<Vec<TagDto>, AppError> {
        let records = self.tags.list_tags(self.db.pool()).await?;
        Ok(records.into_iter().map(TagDto::from).collect())
    }
}
