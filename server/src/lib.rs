//! PromptVault Community API (`/v1`).
//!
//! Backend independiente del cliente local (D-40): Axum + SQLx + PostgreSQL.
//! La app en modo local no importa ni llama a este crate; solo comparte el
//! contrato HTTP documentado en `docs/api/openapi.yaml`.
//!
//! Reglas de seguridad (D-41/D-43):
//! - cero `unsafe`,
//! - sin `unwrap()`/`expect()`/`panic!()` en código productivo,
//! - nunca se registran contraseñas, tokens ni cuerpos de prompts en logs.

#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable,
    clippy::dbg_macro,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

pub mod auth_extractor;
pub mod config;
pub mod email;
pub mod error;
pub mod extract;
pub mod ids;
pub mod rate_limit;
pub mod routes;
pub mod security;
pub mod services;
pub mod state;
pub mod time_utils;
pub mod validation;

pub use config::Config;
pub use error::{ApiError, ApiResult};
pub use routes::build_router;
pub use state::AppState;

/// Migraciones embebidas del servidor (append-only).
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");
