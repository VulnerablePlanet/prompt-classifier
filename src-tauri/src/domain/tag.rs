//! Entidad `Tag`: término del vocabulario controlado (RF-04, RN-09).
//!
//! El dominio no conoce la persistencia: la capa de servicios resuelve nombres
//! a ids y decide el `usage_count`.

/// Slug de reserva cuando la entrada no produce ninguno válido.
const FALLBACK_SLUG: &str = "tag";

#[derive(Debug, Clone)]
pub struct Tag {
    pub id: i64,
    pub uuid: String,
    pub name: String,
    pub slug: String,
    /// Color opcional, solo afecta la UI.
    pub color: Option<String>,
    /// Contador denormalizado de prompts asignados.
    pub usage_count: i64,
    pub status: TagStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagStatus {
    Active,
    Trashed,
}

impl TagStatus {
    #[must_use]
    pub fn as_db(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Trashed => "trashed",
        }
    }
}

/// RN-09: valida el nombre del tag por cantidad de caracteres (no bytes).
///
/// # Errors
/// [`crate::domain::errors::TagDomainError::EmptyName`] si está vacío o
/// [`crate::domain::errors::TagDomainError::NameTooLong`] si supera
/// [`crate::domain::errors::MAX_NAME_CHARS`].
pub fn validate_tag_name(name: &str) -> Result<(), crate::domain::errors::TagDomainError> {
    use crate::domain::errors::{TagDomainError, MAX_NAME_CHARS};

    if name.trim().is_empty() {
        return Err(TagDomainError::EmptyName);
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(TagDomainError::NameTooLong {
            limit: MAX_NAME_CHARS,
        });
    }
    Ok(())
}

/// Convierte un texto arbitrario en un slug ASCII: minúsculas, sin acentos,
/// símbolos y espacios reemplazados por `-`, sin repetirlos ni dejarlos en los
/// extremos. Si no queda nada usable, devuelve [`FALLBACK_SLUG`].
#[must_use]
pub fn slugify(input: &str) -> String {
    let mut slug = String::with_capacity(input.len());
    let mut previous_dash = true; // arranca en true para podar guiones iniciales

    for ch in input.chars() {
        // Solo se normaliza lo que aparece en español del producto; el resto de
        // caracteres no alfanuméricos se trata como separador.
        let lowered = strip_spanish_accent(ch).to_ascii_lowercase();
        if lowered.is_ascii_alphanumeric() {
            slug.push(lowered);
            previous_dash = false;
        } else if !previous_dash {
            // Cualquier separador o símbolo se convierte en un único guion.
            slug.push('-');
            previous_dash = true;
        }
    }

    while slug.ends_with('-') {
        slug.pop();
    }

    if slug.is_empty() {
        return FALLBACK_SLUG.to_string();
    }
    slug
}

/// Quita el acento de las vocales y la diéresis de la `u` del español. Todo lo
/// demás pasa sin cambios (luego `slugify` filtra lo que no sea alfanumérico).
#[must_use]
fn strip_spanish_accent(ch: char) -> char {
    match ch {
        'á' | 'Á' => 'a',
        'é' | 'É' => 'e',
        'í' | 'Í' => 'i',
        'ó' | 'Ó' => 'o',
        'ú' | 'Ú' | 'ü' | 'Ü' => 'u',
        'ñ' | 'Ñ' => 'n',
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::errors::MAX_NAME_CHARS;

    #[test]
    fn slugify_convierte_mayusculas_y_espacios() {
        assert_eq!(slugify("Machine Learning"), "machine-learning");
    }

    #[test]
    fn slugify_quita_acentos() {
        assert_eq!(slugify("Análisis de Datos"), "analisis-de-datos");
    }

    #[test]
    fn slugify_colapsa_simbolos_repetidos() {
        assert_eq!(slugify("C++ /  Rust  !!"), "c-rust");
    }

    #[test]
    fn slugify_vacio_cahe_en_reserva() {
        assert_eq!(slugify("/// ###"), FALLBACK_SLUG);
    }

    #[test]
    fn validate_tag_name_rechaza_vacio() {
        assert!(validate_tag_name("   ").is_err());
    }

    #[test]
    fn validate_tag_name_acepta_limite_exacto() {
        let exact = "a".repeat(MAX_NAME_CHARS);
        assert!(validate_tag_name(&exact).is_ok());
    }

    #[test]
    fn validate_tag_name_rechaza_uno_de_mas() {
        let too_long = "a".repeat(MAX_NAME_CHARS + 1);
        assert!(validate_tag_name(&too_long).is_err());
    }
}
