//! Fechas UTC en ISO-8601 con milisegundos, como exige el contrato `/v1`.

use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime, UtcOffset};

/// Instante actual en UTC.
#[must_use]
pub fn now_utc() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

/// Suma segundos a un instante.
#[must_use]
pub fn add_secs(base: OffsetDateTime, secs: i64) -> OffsetDateTime {
    base + Duration::seconds(secs)
}

/// Formatea un instante como `YYYY-MM-DDTHH:MM:SS.mmmZ`.
#[must_use]
pub fn format_ts(value: OffsetDateTime) -> String {
    let utc = value.to_offset(UtcOffset::UTC);
    let date = utc.date();
    let time = utc.time();
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        date.year(),
        u8::from(date.month()),
        date.day(),
        time.hour(),
        time.minute(),
        time.second(),
        time.millisecond()
    )
}

/// Interpreta una fecha ISO-8601 (RFC 3339) y la normaliza a UTC.
#[must_use]
pub fn parse_ts(value: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(value, &Rfc3339)
        .ok()
        .map(|parsed| parsed.to_offset(UtcOffset::UTC))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ida_y_vuelta_iso8601() {
        let now = now_utc();
        let text = format_ts(now);
        assert!(text.ends_with('Z'));
        assert_eq!(text.len(), 24);
        let parsed = parse_ts(&text);
        assert!(parsed.is_some());
    }

    #[test]
    fn rechaza_texto_invalido() {
        assert!(parse_ts("no-es-fecha").is_none());
    }

    #[test]
    fn suma_segundos() {
        let base = parse_ts("2026-01-01T00:00:00.000Z");
        let Some(base) = base else {
            return;
        };
        assert_eq!(format_ts(add_secs(base, 90)), "2026-01-01T00:01:30.000Z");
    }
}
