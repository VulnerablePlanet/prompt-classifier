//! Adaptadores IPC delgados (D-15).
//!
//! Resolución: deserialize DTO → llamar servicio → mapear dominio→DTO → `AppError`.
//! CERO lógica de negocio acá: si apareciera, es un bug de capa.

pub mod app;
#[cfg(feature = "community")]
pub mod community;
pub mod prompt;
pub mod taxonomy;

pub use app::{app_restore_backup, app_status, vault_export, vault_import};
pub use prompt::{
    prompt_create, prompt_delete_permanently, prompt_get, prompt_list, prompt_record_usage,
    prompt_restore, prompt_restore_version, prompt_search, prompt_toggle_favorite, prompt_trash,
    prompt_update,
};
pub use taxonomy::{category_create, category_list, tag_list};
