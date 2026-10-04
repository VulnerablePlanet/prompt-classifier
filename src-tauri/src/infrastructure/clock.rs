//! Reloj inyectable (D-21).
//!
//! Los timestamps (`created_at`, `applied_at`, `occurred_at`) son parte de las
//! reglas de negocio (RN-04/RN-05). Usar `SystemTime::now()` directo los haría
//! no deterministas y rompería los asserts de versionado. Los tests inyectan
//! un reloj fijo.

use time::format_description::well_known::Iso8601;
use time::OffsetDateTime;

/// Sello canónico: ISO-8601 UTC con precisión de milisegundos (D-08).
/// Es lexicográficamente ordenable, lo que permite ordenar por texto.
#[must_use]
pub fn now_iso() -> String {
    OffsetDateTime::now_utc()
        .format(&Iso8601::DEFAULT)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string())
}

pub trait Clock: Send + Sync {
    /// Devuelve el instante actual como ISO-8601 UTC.
    fn now_iso(&self) -> String;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_iso(&self) -> String {
        now_iso()
    }
}
