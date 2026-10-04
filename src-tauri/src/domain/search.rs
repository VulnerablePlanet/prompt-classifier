//! Utilidades de búsqueda del dominio (puras, testeables).

/// Sanitiza la entrada del usuario para la sintaxis MATCH de FTS5.
///
/// Solo se conservan caracteres alfanuméricos y espacios: los operadores de
/// FTS5 (`"`, `*`, `(`, `-`, `NEAR`) se neutralizan, evitando errores de
/// sintaxis y consultas no intencionales. Múltiples términos se buscan como
/// AND implícito. Se acota a 8 términos para no inflar el plan de consulta.
///
/// `unicode61 remove_diacritics 2` (migración 0001) ya normaliza tildes en el
/// índice, así que no hace falta normalizarlas acá.
#[must_use]
pub fn sanitize_fts_match(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|char| {
            if char.is_alphanumeric() || char.is_whitespace() {
                char
            } else {
                ' '
            }
        })
        .collect();
    cleaned
        .split_whitespace()
        .take(8)
        .collect::<Vec<&str>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutraliza_operadores_de_fts5() {
        assert_eq!(
            sanitize_fts_match("rust AND (code) OR NEAR(x, y)"),
            "rust AND code OR NEAR x y"
        );
    }

    #[test]
    fn conservar_unicode_y_tildes() {
        assert_eq!(
            sanitize_fts_match("búsqueda en español"),
            "búsqueda en español"
        );
    }

    #[test]
    fn acota_a_ocho_terminos() {
        let raw = "uno dos tres cuatro cinco seis siete ocho nueve diez";
        assert_eq!(sanitize_fts_match(raw).split_whitespace().count(), 8);
    }

    #[test]
    fn vacio_cuando_no_hay_terminos_utiles() {
        assert_eq!(sanitize_fts_match("!!! ??? ---"), "");
    }
}
