//! Estado de aplicación: abre la base, ejecuta migraciones y cablea servicios.
//!
//! Tauri mantiene esto en `app.manage()`; los comandos lo reciben por
//! `State<'_, AppState>` sin canales globales.

use std::sync::Arc;

use tauri::{AppHandle, Manager};

use crate::errors::AppError;
use crate::infrastructure::{clock::SystemClock, db::Database, migrator};
use crate::services::{CategoryService, PromptWriter, SearchService, TagService};

pub struct AppState {
    pub db: Database,
    pub prompt_writer: PromptWriter,
    pub search: SearchService,
    pub categories: CategoryService,
    pub tags: TagService,
}

impl AppState {
    /// Abre la base en el directorio de datos de la app y deja el esquema listo.
    ///
    /// # Errors
    /// Devuelve [`AppError`] si no se puede crear el directorio, abrir la base
    /// o si las migraciones fallan (checksum alterada o invariantes rotas).
    pub fn build(app: &AppHandle) -> Result<Self, AppError> {
        tauri::async_runtime::block_on(async move {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;

            let db_path = data_dir.join(Database::FILENAME);
            tracing::info!(path = %db_path.display(), "abriendo base de datos");

            let db = Database::open(&db_path).await?;

            // Migrador propio (D-20): backup + checksum + invariantes.
            let outcome = migrator::ensure_schema(db.pool(), &db_path, &SystemClock).await?;
            tracing::info!(?outcome, "esquema verificado");

            let clock = Arc::new(SystemClock);
            Ok(Self {
                prompt_writer: PromptWriter::new(db.clone(), clock.clone()),
                search: SearchService::new(db.clone()),
                categories: CategoryService::new(db.clone(), clock),
                tags: TagService::new(db.clone()),
                db,
            })
        })
    }
}
