//! Adaptadores IPC delgados (D-15).
//!
//! Resolución: deserialize DTO → llamar servicio → mapear dominio→DTO → `AppError`.
//! CERO lógica de negocio acá: si apareciera, es un bug de capa.

pub mod prompt;
pub mod taxonomy;

pub use prompt::{prompt_create, prompt_search};
pub use taxonomy::{category_create, category_list, tag_list};
