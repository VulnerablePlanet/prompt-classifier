//! Reglas de validación estrictas (D-41): email, contraseña y límites.
//!
//! La misma política de contraseña debe aplicarse en el cliente. Nunca se
//! recorta ni normaliza la contraseña en silencio.

use std::sync::LazyLock;

use regex::Regex;

pub const MAX_EMAIL_LEN: usize = 254;
pub const MIN_PASSWORD_CHARS: usize = 12;
pub const MAX_PASSWORD_CHARS: usize = 128;
pub const MAX_TITLE_CHARS: usize = 200;
pub const MAX_BODY_BYTES: usize = 32 * 1024;
pub const MAX_TAGS_PER_PROMPT: usize = 32;
pub const MAX_TAG_LEN: usize = 64;
pub const MAX_NAME_CHARS: usize = 120;
pub const MAX_DETAIL_CHARS: usize = 1000;
pub const MAX_DEVICE_ID_LEN: usize = 128;
pub const MAX_PAYLOAD_BYTES: usize = 128 * 1024;
pub const MAX_SYNC_OPERATIONS: usize = 100;

static EMAIL_RE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    // Regex acotada: sin backtracking catastrófico y sin comodines abiertos.
    Regex::new(concat!(
        r"^[A-Za-z0-9.!#$%&'*+/=?^_`{|}~-]{1,64}@",
        r"[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?",
        r"(?:\.[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?)+$"
    ))
    .ok()
});

/// Lista local de contraseñas comunes prohibidas (comparación en minúsculas).
const COMMON_PASSWORDS: &[&str] = &[
    "password123!",
    "password1234!",
    "password1!",
    "passw0rd!234",
    "p@ssw0rd1234",
    "qwerty123!@#",
    "qwertyuiop12!",
    "1234567890a!",
    "123456789012a!",
    "admin1234!@#",
    "administrator1!",
    "welcome1!234",
    "welcome1234!",
    "letmein1234!",
    "iloveyou1234!",
    "abc12345678!",
    "abcd1234!@#$",
    "changeme1234!",
    "default1234!",
    "secret1234!@",
    "dragon1234!@#",
    "monkey1234!@#",
    "football1234!",
    "baseball1234!",
    "sunshine1234!",
    "princess1234!",
    "trustno1234!",
    "master1234!@#",
    "login1234!@#",
    "shadow1234!@#",
    "superman1234!",
    "batman1234!@#",
    "starwars1234!",
    "whatever1234!",
    "freedom1234!",
    "hello1234!@#",
    "summer2024!@#",
    "winter2024!@#",
    "spring2024!@#",
    "autumn2024!@#",
    "company1234!",
    "promptvault1!",
    "promptvault123",
    "contrasena123!",
    "contraseña123!",
    "contrasena1234!",
    "contraseña1234!",
    "qwertyuiop123!",
    "asdfghjkl123!",
    "zxcvbnm1234!",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmailError {
    Empty,
    TooLong,
    Invalid,
}

/// Valida y normaliza un email a minúsculas sin recortar espacios.
///
/// # Errors
/// [`EmailError`] si falta, excede el largo máximo o no cumple el formato.
pub fn normalize_email(raw: &str) -> Result<String, EmailError> {
    if raw.is_empty() {
        return Err(EmailError::Empty);
    }
    if raw.len() > MAX_EMAIL_LEN {
        return Err(EmailError::TooLong);
    }
    let Some(regex) = EMAIL_RE.as_ref() else {
        return Err(EmailError::Invalid);
    };
    if !regex.is_match(raw) {
        return Err(EmailError::Invalid);
    }
    let Some((local, _domain)) = raw.rsplit_once('@') else {
        return Err(EmailError::Invalid);
    };
    if local.starts_with('.') || local.ends_with('.') || local.contains("..") {
        return Err(EmailError::Invalid);
    }
    Ok(raw.to_ascii_lowercase())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordError {
    TooShort,
    TooLong,
    MissingLowercase,
    MissingUppercase,
    MissingDigit,
    MissingSymbol,
    Common,
}

/// Aplica la política de contraseña de D-41 sin mutar el texto.
///
/// # Errors
/// [`PasswordError`] con el requisito incumplido.
pub fn validate_password(password: &str) -> Result<(), PasswordError> {
    let chars: Vec<char> = password.chars().collect();
    if chars.len() < MIN_PASSWORD_CHARS {
        return Err(PasswordError::TooShort);
    }
    if chars.len() > MAX_PASSWORD_CHARS {
        return Err(PasswordError::TooLong);
    }
    let has_lower = chars.iter().any(|ch| ch.is_lowercase());
    let has_upper = chars.iter().any(|ch| ch.is_uppercase());
    let has_digit = chars.iter().any(|ch| ch.is_ascii_digit());
    let has_symbol = chars
        .iter()
        .any(|ch| !ch.is_alphanumeric() && !ch.is_whitespace());
    if !has_lower {
        return Err(PasswordError::MissingLowercase);
    }
    if !has_upper {
        return Err(PasswordError::MissingUppercase);
    }
    if !has_digit {
        return Err(PasswordError::MissingDigit);
    }
    if !has_symbol {
        return Err(PasswordError::MissingSymbol);
    }
    let lowered = password.to_lowercase();
    if COMMON_PASSWORDS.contains(&lowered.as_str()) {
        return Err(PasswordError::Common);
    }
    Ok(())
}

/// Valida el `deviceId` de sincronización (identificador local opaco).
#[must_use]
pub fn is_valid_device_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_DEVICE_ID_LEN
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normaliza_email_valido() {
        assert_eq!(
            normalize_email("Usuario@Example.COM"),
            Ok("usuario@example.com".to_string())
        );
        for bad in [
            "",
            "sin-arroba",
            "a@b",
            "a..b@example.com",
            ".a@example.com",
            "a.@example.com",
            " a@example.com",
            "a@example.com ",
            "a@-example.com",
        ] {
            assert!(normalize_email(bad).is_err(), "debía rechazar {bad:?}");
        }
        let long = format!("{}@example.com", "a".repeat(250));
        assert_eq!(normalize_email(&long), Err(EmailError::TooLong));
    }

    #[test]
    fn acepta_password_fuerte() {
        assert_eq!(validate_password("Clave-Segura-2026!"), Ok(()));
        assert_eq!(validate_password("Ñandú—Verde—42x!"), Ok(()));
    }

    #[test]
    fn rechaza_password_debil_y_comun() {
        assert_eq!(validate_password("corta"), Err(PasswordError::TooShort));
        assert_eq!(
            validate_password(&format!("Aa1!{}", "x".repeat(130))),
            Err(PasswordError::TooLong)
        );
        assert_eq!(
            validate_password("CLAVE-SEGURA-2026!"),
            Err(PasswordError::MissingLowercase)
        );
        assert_eq!(
            validate_password("clave-segura-2026!"),
            Err(PasswordError::MissingUppercase)
        );
        assert_eq!(
            validate_password("Clave-Segura-Sin-Digito!"),
            Err(PasswordError::MissingDigit)
        );
        assert_eq!(
            validate_password("Clave Segura 2026"),
            Err(PasswordError::MissingSymbol)
        );
        assert_eq!(
            validate_password("Password123!"),
            Err(PasswordError::Common)
        );
    }

    #[test]
    fn device_id_acotado() {
        assert!(is_valid_device_id("01HZX-device_01"));
        assert!(!is_valid_device_id(""));
        assert!(!is_valid_device_id("con espacio"));
        assert!(!is_valid_device_id(&"a".repeat(129)));
    }
}
