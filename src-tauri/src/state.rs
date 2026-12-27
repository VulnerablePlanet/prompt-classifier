//! Estado de aplicación: abre la base, ejecuta migraciones y cablea servicios.
//!
//! Tauri mantiene esto en `app.manage()`; los comandos reciben [`AppBootstrap`]
//! para evitar que un fallo de arranque termine en `panic` silencioso (H-06).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tauri::{AppHandle, Manager};
use tokio::sync::{Mutex, RwLock};

#[cfg(feature = "community")]
use crate::community::http::api_base_url_from_env;
#[cfg(feature = "community")]
use crate::community::service::CommunityService;
#[cfg(feature = "community")]
use crate::community::sync::CommunitySync;
#[cfg(feature = "community")]
use crate::community::tokens::{KeyringTokenStore, TokenStore};
use crate::dto::AppStatusDto;
use crate::errors::AppError;
use crate::infrastructure::{clock::SystemClock, db::Database, migrator};
use crate::services::{
    CategoryService, PromptReader, PromptWriter, SearchService, SyncService, TagService,
    VaultIoService,
};

#[derive(Clone)]
pub struct AppState {
    pub db: Database,
    pub prompt_writer: PromptWriter,
    pub prompt_reader: PromptReader,
    pub search: SearchService,
    pub categories: CategoryService,
    pub tags: TagService,
    pub vault_io: VaultIoService,
    pub sync: SyncService,
    /// Servicio de cuenta y catálogo comunitario (feature `community`).
    #[cfg(feature = "community")]
    pub community: CommunityService,
    /// Motor de push/pull del modo Comunidad (feature `community`).
    #[cfg(feature = "community")]
    pub community_sync: CommunitySync,
}

impl AppState {
    /// Abre la base en el directorio de datos de la app y deja el esquema listo.
    ///
    /// # Errors
    /// Devuelve [`AppError`] si no se puede crear el directorio, abrir la base
    /// o si las migraciones fallan (checksum alterada o invariantes rotas).
    pub fn build(app: &AppHandle) -> Result<Self, AppError> {
        let data_dir = app.path().app_data_dir()?;
        std::fs::create_dir_all(&data_dir)?;
        let db_path = data_dir.join(Database::FILENAME);
        tauri::async_runtime::block_on(Self::build_at_path(&db_path))
    }

    /// Abre la base en una ruta explícita, verifica invariantes y construye los servicios.
    ///
    /// # Errors
    /// Devuelve [`AppError`] si falla la apertura de la base o la verificación del esquema.
    pub async fn build_at_path(db_path: &Path) -> Result<Self, AppError> {
        tracing::info!(path = %db_path.display(), "abriendo base de datos");

        let db = Database::open(db_path).await?;
        let outcome = match migrator::ensure_schema(db.pool(), db_path, &SystemClock).await {
            Ok(outcome) => outcome,
            Err(error) => {
                // En Windows, los handles del pool impiden borrar `-wal`/`-shm`
                // al restaurar un respaldo si no se cierran explícitamente.
                db.pool().close().await;
                return Err(error);
            }
        };
        tracing::info!(?outcome, "esquema verificado");

        let clock = Arc::new(SystemClock);
        #[cfg(feature = "community")]
        let (community, community_sync) = {
            let tokens: Arc<dyn TokenStore> = Arc::new(KeyringTokenStore::new(
                KeyringTokenStore::DEFAULT_SERVICE,
                KeyringTokenStore::DEFAULT_ACCOUNT,
            ));
            let community = CommunityService::production(api_base_url_from_env(), tokens)?;
            let community_sync = CommunitySync::new(db.clone(), community.client());
            (community, community_sync)
        };
        Ok(Self {
            prompt_writer: PromptWriter::new(db.clone(), clock.clone()),
            prompt_reader: PromptReader::new(db.clone()),
            search: SearchService::new(db.clone()),
            categories: CategoryService::new(db.clone(), clock.clone()),
            tags: TagService::new(db.clone()),
            vault_io: VaultIoService::new(db.clone(), clock),
            sync: SyncService::new(db.clone()),
            #[cfg(feature = "community")]
            community,
            #[cfg(feature = "community")]
            community_sync,
            db,
        })
    }
}

enum BootstrapState {
    Ready(Box<AppState>),
    Failed { error: AppError, db_path: PathBuf },
}

/// Contenedor resiliente del arranque. Si la base falla al abrir, mantiene
/// viva la ventana para que la UI muestre el modo recuperación (H-06).
pub struct AppBootstrap {
    inner: RwLock<BootstrapState>,
    /// Serializa las recuperaciones para que dos invocaciones concurrentes no
    /// copien ni renombren el mismo respaldo al mismo tiempo.
    recovery: Mutex<()>,
}

impl AppBootstrap {
    /// Inicializa el estado sin propagar errores fatales a `tauri::Builder::setup`.
    #[must_use]
    pub fn init(app: &AppHandle) -> Self {
        let state = match app.path().app_data_dir() {
            Ok(data_dir) => {
                if let Err(error) = std::fs::create_dir_all(&data_dir) {
                    tracing::error!(%error, "no se pudo crear el directorio de datos");
                    BootstrapState::Failed {
                        error: AppError::from(error),
                        db_path: data_dir.join(Database::FILENAME),
                    }
                } else {
                    let db_path = data_dir.join(Database::FILENAME);
                    match tauri::async_runtime::block_on(AppState::build_at_path(&db_path)) {
                        Ok(app_state) => BootstrapState::Ready(Box::new(app_state)),
                        Err(error) => {
                            tracing::error!(%error, "fallo al inicializar PromptVault");
                            BootstrapState::Failed { error, db_path }
                        }
                    }
                }
            }
            Err(error) => {
                tracing::error!(%error, "no se pudo resolver app_data_dir");
                BootstrapState::Failed {
                    error: AppError::from(error),
                    db_path: PathBuf::from(Database::FILENAME),
                }
            }
        };

        Self {
            inner: RwLock::new(state),
            recovery: Mutex::new(()),
        }
    }

    /// Devuelve un clon barato del estado operativo o el error de arranque.
    ///
    /// # Errors
    /// [`AppError`] registrado durante la inicialización si la base no está lista.
    pub async fn ready(&self) -> Result<AppState, AppError> {
        match &*self.inner.read().await {
            BootstrapState::Ready(state) => Ok((**state).clone()),
            BootstrapState::Failed { error, .. } => Err(error.clone()),
        }
    }

    /// Informa a la UI si la aplicación arrancó correctamente o requiere recuperación.
    pub async fn status(&self) -> AppStatusDto {
        match &*self.inner.read().await {
            BootstrapState::Ready(_) => AppStatusDto {
                ready: true,
                error: None,
                has_backup: false,
            },
            BootstrapState::Failed { error, db_path } => AppStatusDto {
                ready: false,
                error: Some(error.clone()),
                has_backup: migrator::latest_backup(db_path).is_some(),
            },
        }
    }

    /// Intenta restaurar el respaldo automático más reciente y reabrir la base.
    ///
    /// # Errors
    /// [`AppError`] si no hay respaldo o si la restauración sigue fallando.
    pub async fn restore_latest_backup(&self) -> Result<AppStatusDto, AppError> {
        // Un segundo clic mientras se recupera debe esperar y ver el estado
        // resultante, no lanzar otra restauración sobre los mismos archivos.
        let _recovery = self.recovery.lock().await;

        let db_path = {
            let guard = self.inner.read().await;
            match &*guard {
                BootstrapState::Ready(_) => {
                    return Ok(AppStatusDto {
                        ready: true,
                        error: None,
                        has_backup: false,
                    });
                }
                BootstrapState::Failed { db_path, .. } => db_path.clone(),
            }
        };

        // La copia y los reintentos con `thread::sleep` son bloqueantes: no
        // deben ocupar un worker del runtime async.
        let restore_path = db_path.clone();
        let restored =
            tokio::task::spawn_blocking(move || migrator::restore_latest_backup(&restore_path))
                .await
                .map_err(|error| AppError::fatal("app.join", error.to_string()))??;
        if !restored {
            return Err(AppError::not_found(
                "migration.backup_missing",
                "no hay ningún respaldo disponible para restaurar",
            ));
        }

        let outcome = Self::build_at_path_blocking(db_path.clone()).await?;
        let mut guard = self.inner.write().await;
        match outcome {
            Ok(app_state) => {
                *guard = BootstrapState::Ready(Box::new(app_state));
                Ok(AppStatusDto {
                    ready: true,
                    error: None,
                    has_backup: false,
                })
            }
            Err(error) => {
                let has_backup = migrator::latest_backup(&db_path).is_some();
                *guard = BootstrapState::Failed {
                    error: error.clone(),
                    db_path,
                };
                Ok(AppStatusDto {
                    ready: false,
                    error: Some(error),
                    has_backup,
                })
            }
        }
    }

    async fn build_at_path_blocking(
        db_path: PathBuf,
    ) -> Result<Result<AppState, AppError>, AppError> {
        tokio::task::spawn_blocking(move || {
            tauri::async_runtime::block_on(AppState::build_at_path(&db_path))
        })
        .await
        .map_err(|error| AppError::fatal("app.join", error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::clock::SystemClock;
    use crate::infrastructure::migrator::MigrationOutcome;

    #[tokio::test]
    async fn restauraciones_concurrentes_dejan_un_unico_estado_consistente(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::TempDir::new()?;
        let seed_path = dir.path().join("seed.db");
        let seed = Database::open(&seed_path).await?;
        let outcome = migrator::ensure_schema(seed.pool(), &seed_path, &SystemClock).await?;
        assert!(matches!(outcome, MigrationOutcome::Migrated { .. }));

        let backup_dir = dir.path().join("backups");
        std::fs::create_dir_all(&backup_dir)?;
        let backup_path = backup_dir.join("pre-migrate-test.db");
        sqlx::query("VACUUM INTO ?1")
            .bind(backup_path.to_string_lossy().into_owned())
            .execute(seed.pool())
            .await?;
        seed.pool().close().await;
        drop(seed);

        let db_path = dir.path().join(Database::FILENAME);
        let bootstrap = AppBootstrap {
            inner: RwLock::new(BootstrapState::Failed {
                error: AppError::fatal("test.startup", "fallo simulado"),
                db_path: db_path.clone(),
            }),
            recovery: Mutex::new(()),
        };

        let (first, second, third) = tokio::join!(
            bootstrap.restore_latest_backup(),
            bootstrap.restore_latest_backup(),
            bootstrap.restore_latest_backup(),
        );
        for result in [first, second, third] {
            let status = result?;
            assert!(status.ready, "el estado debe quedar operativo");
            assert!(status.error.is_none());
        }
        assert!(bootstrap.status().await.ready);

        let db = Database::open(&db_path).await?;
        let outcome = migrator::ensure_schema(db.pool(), &db_path, &SystemClock).await?;
        assert!(matches!(outcome, MigrationOutcome::UpToDate));
        let integrity: String = sqlx::query_scalar("PRAGMA integrity_check")
            .fetch_one(db.pool())
            .await?;
        assert_eq!(integrity, "ok");
        Ok(())
    }
}
