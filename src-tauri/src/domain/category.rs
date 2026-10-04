//! Entidad `Category`: árbol auto-referente con ruta materializada (D-10).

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
