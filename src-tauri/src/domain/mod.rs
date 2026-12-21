//! Capa de dominio: entidades y reglas de negocio (RN-01…RN-15).
//!
//! Invariante (D-16): este módulo NO conoce `sqlx`, `serde` de IPC ni Tauri.
//! Es 100% testeable sin levantar infraestructura.

pub mod category;
pub mod errors;
pub mod excerpt;
pub mod prompt;
pub mod search;
pub mod sync;
pub mod tag;
