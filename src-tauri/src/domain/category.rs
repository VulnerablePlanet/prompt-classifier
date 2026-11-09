//! Entidad `Category`: árbol auto-referente con ruta materializada (D-10).

use crate::domain::errors::{CategoryDomainError, MAX_NAME_CHARS};

#[derive(Debug, Clone)]
pub struct Category {
    pub id: i64,
    pub uuid: String,
    pub name: String,
    pub parent_id: Option<i64>,
    /// Ruta materializada con separadores a ambos lados: '/3/7/21/'.
    /// Permite consultar un subárbol con `LIKE '/3/%'` en un índice.
    pub path: String,
}

/// RN-10: valida el nombre de la categoría por cantidad de caracteres.
///
/// # Errors
/// [`CategoryDomainError::EmptyName`] si está vacío o
/// [`CategoryDomainError::NameTooLong`] si supera [`MAX_NAME_CHARS`].
pub fn validate_category_name(name: &str) -> Result<(), CategoryDomainError> {
    if name.trim().is_empty() {
        return Err(CategoryDomainError::EmptyName);
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(CategoryDomainError::NameTooLong {
            limit: MAX_NAME_CHARS,
        });
    }
    Ok(())
}

/// Calcula el `path` de una categoría hija. El `path` del padre **ya viene con
/// barras a ambos lados** (`"/3/7/"`), de modo que concatenar el id de la hija
/// y cerrar produce la forma canónica `"/3/7/21/"`.
///
/// Una raíz se calcula con `parent_path` = `"/"`, de modo que su propio path
/// queda `"/21/"` y el de sus hijas `"/21/34/"`: toda categoría, raíces
/// incluidas, lleva su id en el path.
#[must_use]
pub fn child_path(parent_path: &str, child_id: i64) -> String {
    format!("{parent_path}{child_id}/")
}

/// RN-15: `true` si `candidate_path` es descendiente de `ancestor_path`, es
/// decir, si el ancestro es prefijo de la ruta. Se usa para rechazar movimientos
/// que crearían un ciclo antes de tocar la base.
#[must_use]
pub fn is_descendant_path(candidate_path: &str, ancestor_path: &str) -> bool {
    candidate_path.starts_with(ancestor_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn child_path_concats_canonical_form() {
        assert_eq!(child_path("/3/", 7), "/3/7/");
    }

    #[test]
    fn child_path_root_produce_single_segment() {
        assert_eq!(child_path("/", 21), "/21/");
    }

    #[test]
    fn child_path_nested() {
        assert_eq!(child_path("/3/7/", 21), "/3/7/21/");
    }

    #[test]
    fn is_descendant_path_detecta_subarbol() {
        assert!(is_descendant_path("/3/7/21/", "/3/"));
        assert!(is_descendant_path("/3/", "/3/"));
    }

    #[test]
    fn is_descendant_path_rechaza_hermano() {
        assert!(!is_descendant_path("/3/7/", "/30/"));
    }

    #[test]
    fn validate_category_name_rechaza_vacio() {
        assert!(validate_category_name("").is_err());
        assert!(validate_category_name("   ").is_err());
    }

    #[test]
    fn validate_category_name_rechaza_exceso() {
        let too_long = "a".repeat(MAX_NAME_CHARS + 1);
        assert!(validate_category_name(&too_long).is_err());
    }
}
