//! DTOs del estado de arranque y recuperación (H-06).

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::errors::AppError;

/// Estado de salud del núcleo al iniciar la app.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppStatusDto {
    pub ready: bool,
    pub error: Option<AppError>,
    pub has_backup: bool,
}
