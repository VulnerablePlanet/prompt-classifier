//! Entidad `Prompt`: identidad y metadata. El contenido vivirá en `PromptVersion`
//! (cadena inmutable, RN-04). El dominio no conoce la persistencia.

#[derive(Debug, Clone)]
pub struct Prompt {
    pub id: i64,
    pub uuid: String,
    pub title: String,
    pub current_version_number: i64,
    pub status: PromptStatus,
    pub is_favorite: bool,
    pub use_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptStatus {
    Active,
    Trashed,
}

impl PromptStatus {
    #[must_use]
    pub fn as_db(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Trashed => "trashed",
        }
    }
}
