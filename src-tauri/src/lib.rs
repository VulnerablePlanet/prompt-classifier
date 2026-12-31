//! `PromptVault` — núcleo Rust.
//!
//! Capas (FASE 3): `commands` → `services` → `repositories` → SQLite.
//! El dominio es puro (sin I/O); la transacción vive en los servicios.
//!
//! Reglas de oro del crate:
//! - cero `unsafe`,
//! - cero `unwrap()`/`expect()`/`panic!()` en productivo (clippy deny),
//! - el contrato IPC se genera con tauri-specta (sin drift).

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
    clippy::cast_sign_loss,
    clippy::must_use_candidate
)]
#![warn(clippy::missing_errors_doc, clippy::doc_markdown)]

pub mod commands;
#[cfg(feature = "community")]
pub mod community;
pub mod domain;
pub mod dto;
pub mod errors;
pub mod infrastructure;
pub mod repositories;
pub mod services;
pub mod state;

use tauri::Manager;

pub use state::{AppBootstrap, AppState};

/// Construye el contrato IPC tipado (D-18).
/// Único lugar del código que enumera los comandos expuestos al frontend.
#[cfg(not(feature = "community"))]
#[must_use]
pub fn build_specta() -> tauri_specta::Builder<tauri::Wry> {
    tauri_specta::Builder::<tauri::Wry>::new().commands(tauri_specta::collect_commands![
        commands::app::app_status,
        commands::app::app_restore_backup,
        commands::app::vault_export,
        commands::app::vault_import,
        commands::prompt::prompt_create,
        commands::prompt::prompt_search,
        commands::prompt::prompt_list,
        commands::prompt::prompt_get,
        commands::prompt::prompt_update,
        commands::prompt::prompt_restore_version,
        commands::prompt::prompt_toggle_favorite,
        commands::prompt::prompt_trash,
        commands::prompt::prompt_restore,
        commands::prompt::prompt_delete_permanently,
        commands::prompt::prompt_record_usage,
        commands::taxonomy::category_create,
        commands::taxonomy::category_list,
        commands::taxonomy::tag_list,
    ])
}

/// Construye el contrato IPC tipado (D-18), sumando los comandos del modo
/// Comunidad solo cuando la feature `community` está activa. Los bindings por
/// defecto (sin feature) no cambian (D-39).
#[cfg(feature = "community")]
#[must_use]
pub fn build_specta() -> tauri_specta::Builder<tauri::Wry> {
    tauri_specta::Builder::<tauri::Wry>::new().commands(tauri_specta::collect_commands![
        commands::app::app_status,
        commands::app::app_restore_backup,
        commands::app::vault_export,
        commands::app::vault_import,
        commands::prompt::prompt_create,
        commands::prompt::prompt_search,
        commands::prompt::prompt_list,
        commands::prompt::prompt_get,
        commands::prompt::prompt_update,
        commands::prompt::prompt_restore_version,
        commands::prompt::prompt_toggle_favorite,
        commands::prompt::prompt_trash,
        commands::prompt::prompt_restore,
        commands::prompt::prompt_delete_permanently,
        commands::prompt::prompt_record_usage,
        commands::taxonomy::category_create,
        commands::taxonomy::category_list,
        commands::taxonomy::tag_list,
        commands::community::community_session_status,
        commands::community::community_register,
        commands::community::community_login,
        commands::community::community_refresh_session,
        commands::community::community_logout,
        commands::community::community_verify_email,
        commands::community::community_forgot_password,
        commands::community::community_reset_password,
        commands::community::community_me,
        commands::community::community_sessions,
        commands::community::community_export_account,
        commands::community::community_revoke_all_sessions,
        commands::community::community_delete_account,
        commands::community::community_list_prompts,
        commands::community::community_get_prompt,
        commands::community::community_publish_prompt,
        commands::community::community_publish_local,
        commands::community::community_import_prompt,
        commands::community::community_set_mark,
        commands::community::community_list_collection,
        commands::community::community_update_prompt,
        commands::community::community_delete_prompt,
        commands::community::community_copy_prompt,
        commands::community::community_report_prompt,
        commands::community::community_sync_status,
        commands::community::community_sync_now,
    ])
}

/// Punto de entrada de escritorio y móvil.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let specta_builder = build_specta();

    // En desarrollo (o si lo pide la var de entorno) regenera los bindings TS
    // para que el frontend no desincronice (D-18).
    // Se ejecuta antes de levantar la ventana y es seguro aunque la UI no abra.
    if cfg!(debug_assertions) || std::env::var("PROMPTVAULT_EXPORT_BINDINGS").is_ok() {
        let path = std::env::var("PROMPTVAULT_BINDINGS_PATH").unwrap_or_else(|_| {
            // Cada build regenera los suyos: los de Comunidad no pisan los normales.
            let name = if cfg!(feature = "community") {
                "bindings.community.ts"
            } else {
                "bindings.ts"
            };
            format!("{}/../src/lib/api/{name}", env!("CARGO_MANIFEST_DIR"))
        });
        match specta_builder.export(specta_typescript::Typescript::default(), &path) {
            Ok(()) => {
                tracing::info!(%path, "bindings TypeScript exportados");
                // Con la var de entorno explícita el único objetivo es
                // regenerar bindings: salir acá evita levantar la GUI en CI
                // (D-36). En desarrollo (`debug_assertions`) sí se sigue.
                if std::env::var("PROMPTVAULT_EXPORT_BINDINGS").is_ok() {
                    return;
                }
            }
            Err(error) => {
                tracing::error!(%error, "no se pudieron exportar los bindings TypeScript")
            }
        }
    }

    let app = tauri::Builder::default()
        // Actualizaciones in-app (escritorio; en móvil el plugin responde
        // `UnsupportedOs` y la UI enlaza a Releases). El proceso permite
        // reiniciar tras instalar y opener abre enlaces en el navegador.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(specta_builder.invoke_handler())
        .setup(|app| {
            // Nunca aborta el arranque: si la base falla, `AppBootstrap` queda en
            // estado `Failed` para que la UI ofrezca recuperación (H-06).
            app.manage(AppBootstrap::init(app.handle()));
            Ok(())
        })
        .run(tauri::generate_context!());

    if let Err(error) = app {
        tracing::error!(%error, "error fatal al ejecutar PromptVault");
    }
}
