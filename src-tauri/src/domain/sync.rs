//! Identidad global y taxonomía de entidades sincronizables (D-42).
//!
//! Este módulo es puro: no conoce SQL, HTTP ni Tauri. Solo genera ULID y
//! clasifica las entidades que viajan al servidor.

/// Alfabeto Crockford Base32 usado por ULID (sin I, L, O ni U).
const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// Longitud canónica de un ULID.
const ULID_LEN: usize = 26;
/// Caracteres que codifican el timestamp de 48 bits.
const TIMESTAMP_CHARS: usize = 10;

/// Genera un ULID de 26 caracteres.
///
/// Reutiliza `Uuid::now_v7()`: sus primeros 48 bits son el timestamp Unix en
/// milisegundos y los 80 restantes son aleatorios, el mismo layout que un
/// ULID. Así no hace falta una dependencia extra ni un generador propio.
#[must_use]
pub fn new_ulid() -> String {
    encode_ulid(uuid::Uuid::now_v7().as_bytes())
}

/// Codifica 16 bytes (timestamp + aleatoriedad) como ULID Crockford Base32.
fn encode_ulid(bytes: &[u8; 16]) -> String {
    let mut timestamp = 0u64;
    for byte in bytes.iter().take(6) {
        timestamp = (timestamp << 8) | u64::from(*byte);
    }

    let mut randomness = 0u128;
    for byte in bytes.iter().skip(6) {
        randomness = (randomness << 8) | u128::from(*byte);
    }

    let mut out = [0u8; ULID_LEN];
    for slot in out.iter_mut().take(TIMESTAMP_CHARS).rev() {
        *slot = crockford_char(timestamp & 0x1F);
        timestamp >>= 5;
    }
    for slot in out.iter_mut().skip(TIMESTAMP_CHARS).rev() {
        *slot = crockford_char(u64::try_from(randomness & 0x1F).unwrap_or(0));
        randomness >>= 5;
    }

    String::from_utf8_lossy(&out).into_owned()
}

fn crockford_char(value: u64) -> u8 {
    let index = usize::try_from(value & 0x1F).unwrap_or(0);
    CROCKFORD.get(index).copied().unwrap_or(b'0')
}

/// Entidades que participan en la sincronización (D-42 / API `/v1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncEntityType {
    Prompt,
    PromptVersion,
    PromptTag,
    Category,
    Tag,
}

impl SyncEntityType {
    /// Representación estable usada en la base y en el contrato HTTP.
    #[must_use]
    pub fn as_db(self) -> &'static str {
        match self {
            Self::Prompt => "prompt",
            Self::PromptVersion => "prompt_version",
            Self::PromptTag => "prompt_tag",
            Self::Category => "category",
            Self::Tag => "tag",
        }
    }

    /// `true` si el valor es un ULID canónico de 26 caracteres Crockford.
    #[must_use]
    pub fn is_valid_ulid(value: &str) -> bool {
        const ULID_LEN: usize = 26;
        value.len() == ULID_LEN && value.bytes().all(|byte| CROCKFORD.contains(&byte))
    }

    /// Interpreta el valor persistido; `None` si no es una entidad conocida.
    #[must_use]
    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "prompt" => Some(Self::Prompt),
            "prompt_version" => Some(Self::PromptVersion),
            "prompt_tag" => Some(Self::PromptTag),
            "category" => Some(Self::Category),
            "tag" => Some(Self::Tag),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_ulid_tiene_longitud_y_alfabeto_canonicos() {
        let ulid = new_ulid();
        assert_eq!(ulid.len(), ULID_LEN);

        for character in ulid.bytes() {
            assert!(
                CROCKFORD.contains(&character),
                "carácter fuera de Crockford Base32: {character}"
            );
        }
    }

    #[test]
    fn dos_ulid_generados_no_colisionan() {
        let mut seen = std::collections::HashSet::new();
        for _ in 0..1_000 {
            assert!(seen.insert(new_ulid()), "ULID repetido");
        }
    }

    #[test]
    fn la_codificacion_es_determinista_y_respeta_el_timestamp() {
        assert_eq!(encode_ulid(&[0u8; 16]), "0".repeat(ULID_LEN));

        let bytes = [0u8; 16];
        assert_eq!(encode_ulid(&bytes), encode_ulid(&bytes));

        // Los primeros 10 caracteres codifican los 48 bits de timestamp: un
        // valor mayor debe ordenar lexicográficamente después.
        let mut later = [0u8; 16];
        later[5] = 1;
        assert!(encode_ulid(&later) > encode_ulid(&bytes));
    }

    #[test]
    fn las_entidades_sincronizables_hacen_round_trip() {
        for entity in [
            SyncEntityType::Prompt,
            SyncEntityType::PromptVersion,
            SyncEntityType::PromptTag,
            SyncEntityType::Category,
            SyncEntityType::Tag,
        ] {
            assert_eq!(SyncEntityType::from_db(entity.as_db()), Some(entity));
        }
        assert_eq!(SyncEntityType::from_db("desconocida"), None);
    }
}
