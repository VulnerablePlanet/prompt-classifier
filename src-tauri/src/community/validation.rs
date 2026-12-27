//! Validación estricta del cliente, espejo de `server/src/validation.rs` (D-41).
//!
//! La UI valida antes de enviar para dar feedback inmediato, pero el servidor
//! vuelve a validar: acá NUNCA se recorta ni normaliza la contraseña en
//! silencio. El email se normaliza a minúsculas solo después de validarlo.

use std::sync::LazyLock;

use regex::Regex;

use crate::domain::sync::SyncEntityType;
use crate::errors::AppError;

pub const MAX_EMAIL_LEN: usize = 254;
pub const MIN_PASSWORD_CHARS: usize = 12;
pub const MAX_PASSWORD_CHARS: usize = 128;
pub const MAX_TITLE_CHARS: usize = 200;
pub const MAX_BODY_BYTES: usize = 32 * 1024;
pub const MAX_BODY_CHARS: usize = 32_768;
pub const MAX_TAGS_PER_PROMPT: usize = 32;
pub const MAX_TAG_LEN: usize = 64;
pub const MAX_NAME_CHARS: usize = 120;
pub const MAX_DETAIL_CHARS: usize = 1000;
pub const MAX_QUERY_CHARS: usize = 200;
pub const MAX_DEVICE_ID_LEN: usize = 128;
pub const MAX_PAYLOAD_BYTES: usize = 128 * 1024;
pub const MAX_SYNC_OPERATIONS: usize = 100;
pub const MAX_TOKEN_LEN: usize = 512;
pub const MAX_CLIENT_EVENT_ID_CHARS: usize = 128;
pub const MAX_COMMUNITY_PAGE_LIMIT: i64 = 50;
pub const MIN_COMMUNITY_PAGE_LIMIT: i64 = 1;

pub const VALID_LICENSES: [&str; 3] = ["CC0-1.0", "CC-BY-4.0", "MIT"];
pub const REPORT_REASONS: [&str; 6] = [
    "spam",
    "abusive",
    "malware",
    "copyright",
    "personal_data",
    "other",
];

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
/// Copia exacta de `server/src/validation.rs` para no divergir (D-41).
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

/// Valida y normaliza un email a minúsculas sin recortar espacios.
///
/// # Errors
/// [`EmailError`] si falta, excede el largo máximo o no cumple el formato.
pub fn normalize_email_value(raw: &str) -> Result<String, EmailError> {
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

/// Normaliza el email o devuelve el error de validación estable de la API.
///
/// # Errors
/// [`AppError`] `validation.email` con campo `email`.
pub fn normalize_email(raw: &str) -> Result<String, AppError> {
    normalize_email_value(raw).map_err(|error| {
        let message = match error {
            EmailError::Empty => "el email es obligatorio",
            EmailError::TooLong => "el email supera la longitud máxima",
            EmailError::Invalid => "el email no tiene un formato válido",
        };
        AppError::validation("validation.email", message, Some("email".to_string()))
    })
}

/// Valida la política de contraseña sin mutar el texto de entrada.
///
/// # Errors
/// [`PasswordError`] con el requisito incumplido.
pub fn validate_password_value(password: &str) -> Result<(), PasswordError> {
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

/// Valida la contraseña y mapea al error estable `validation.password`.
///
/// # Errors
/// [`AppError`] `validation.password` con campo `password`.
pub fn validate_password(password: &str) -> Result<(), AppError> {
    validate_password_value(password).map_err(|error| {
        let message = match error {
            PasswordError::TooShort => "la contraseña debe tener al menos 12 caracteres",
            PasswordError::TooLong => "la contraseña supera los 128 caracteres",
            PasswordError::MissingLowercase => "la contraseña debe incluir una minúscula",
            PasswordError::MissingUppercase => "la contraseña debe incluir una mayúscula",
            PasswordError::MissingDigit => "la contraseña debe incluir un dígito",
            PasswordError::MissingSymbol => "la contraseña debe incluir un símbolo",
            PasswordError::Common => "la contraseña es demasiado común",
        };
        AppError::validation("validation.password", message, Some("password".to_string()))
    })
}

/// Valida un token opaco de verificación/recuperación (largo y no vacío).
///
/// # Errors
/// [`AppError`] `auth.invalid_token` con campo `token`.
pub fn validate_opaque_token(token: &str) -> Result<(), AppError> {
    if token.is_empty() || token.len() > MAX_TOKEN_LEN {
        return Err(AppError::validation(
            "auth.invalid_token",
            "token inválido, usado o expirado",
            Some("token".to_string()),
        ));
    }
    Ok(())
}

/// `true` si el `deviceId` cumple `[A-Za-z0-9_-]{1,128}`.
#[must_use]
pub fn is_valid_device_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_DEVICE_ID_LEN
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Valida un campo ULID canónico.
///
/// # Errors
/// [`AppError`] `validation.invalid` con el campo indicado.
pub fn validate_ulid(value: &str, field: &str) -> Result<(), AppError> {
    if SyncEntityType::is_valid_ulid(value) {
        Ok(())
    } else {
        Err(AppError::validation(
            "validation.invalid",
            format!("{field} debe ser un ULID"),
            Some(field.to_string()),
        ))
    }
}

/// Valida `versionNumber` como entero positivo dentro de `i32::MAX`.
///
/// # Errors
/// [`AppError`] `validation.invalid` con campo `versionNumber`.
pub fn validate_version_number(raw: &str) -> Result<i64, AppError> {
    let parsed = raw.parse::<i64>().ok();
    match parsed {
        Some(value) if (1..=i64::from(i32::MAX)).contains(&value) => Ok(value),
        _ => Err(AppError::validation(
            "validation.invalid",
            "versionNumber debe ser un entero positivo",
            Some("versionNumber".to_string()),
        )),
    }
}

/// Valida el título comunitario (recorta espacios, 1..=200 caracteres).
///
/// # Errors
/// [`AppError`] `validation.invalid` con campo `title`.
pub fn validate_title(raw: &str) -> Result<String, AppError> {
    let title = raw.trim();
    if title.is_empty() {
        return Err(AppError::validation(
            "validation.invalid",
            "el título es obligatorio",
            Some("title".to_string()),
        ));
    }
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err(AppError::validation(
            "validation.invalid",
            "el título supera los 200 caracteres",
            Some("title".to_string()),
        ));
    }
    Ok(title.to_string())
}

/// Sanea el cuerpo comunitario: elimina controles salvo `\n` y `\t`.
#[must_use]
pub fn sanitize_plain_text(raw: &str) -> String {
    raw.chars()
        .filter(|ch| !ch.is_control() || *ch == '\n' || *ch == '\t')
        .collect()
}

/// Valida el cuerpo comunitario ya saneado (no vacío y dentro de límites).
///
/// # Errors
/// [`AppError`] `validation.invalid` con campo `body`.
pub fn validate_body(raw: &str) -> Result<String, AppError> {
    let body = sanitize_plain_text(raw);
    if body.trim().is_empty() {
        return Err(AppError::validation(
            "validation.invalid",
            "el cuerpo del prompt es obligatorio",
            Some("body".to_string()),
        ));
    }
    if body.len() > MAX_BODY_BYTES || body.chars().count() > MAX_BODY_CHARS {
        return Err(AppError::validation(
            "validation.invalid",
            "el cuerpo del prompt supera el tamaño máximo",
            Some("body".to_string()),
        ));
    }
    Ok(body)
}

/// Valida la categoría opcional (recorta; vacía = `None`; máximo 120).
///
/// # Errors
/// [`AppError`] `validation.invalid` con campo `category`.
pub fn validate_category(raw: Option<&str>) -> Result<Option<String>, AppError> {
    match raw {
        None => Ok(None),
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            if trimmed.chars().count() > MAX_NAME_CHARS {
                return Err(AppError::validation(
                    "validation.invalid",
                    "la categoría supera los 120 caracteres",
                    Some("category".to_string()),
                ));
            }
            Ok(Some(trimmed.to_string()))
        }
    }
}

/// Valida y deduplica tags (recortados, no vacíos, máximo 64 y 32 en total).
///
/// # Errors
/// [`AppError`] `validation.invalid` con campo `tags`.
pub fn validate_tags(raw: &[String]) -> Result<Vec<String>, AppError> {
    if raw.len() > MAX_TAGS_PER_PROMPT {
        return Err(AppError::validation(
            "validation.invalid",
            "demasiados tags",
            Some("tags".to_string()),
        ));
    }
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(raw.len());
    for tag in raw {
        let trimmed = tag.trim();
        if trimmed.is_empty() {
            return Err(AppError::validation(
                "validation.invalid",
                "los tags no pueden estar vacíos",
                Some("tags".to_string()),
            ));
        }
        if trimmed.chars().count() > MAX_TAG_LEN {
            return Err(AppError::validation(
                "validation.invalid",
                "un tag supera los 64 caracteres",
                Some("tags".to_string()),
            ));
        }
        if seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    Ok(out)
}

/// Valida una licencia permitida por el catálogo.
///
/// # Errors
/// [`AppError`] `validation.invalid` con campo `license`.
pub fn validate_license(raw: &str) -> Result<String, AppError> {
    if VALID_LICENSES.contains(&raw) {
        Ok(raw.to_string())
    } else {
        Err(AppError::validation(
            "validation.invalid",
            "licencia no permitida",
            Some("license".to_string()),
        ))
    }
}

/// Valida un motivo de reporte recortando espacios.
///
/// # Errors
/// [`AppError`] `validation.invalid` con campo `reason`.
pub fn validate_report_reason(raw: &str) -> Result<String, AppError> {
    let reason = raw.trim();
    if REPORT_REASONS.contains(&reason) {
        Ok(reason.to_string())
    } else {
        Err(AppError::validation(
            "validation.invalid",
            "motivo de reporte no permitido",
            Some("reason".to_string()),
        ))
    }
}

/// Valida el detalle opcional de un reporte (recorta, vacío = `None`, máx. 1000).
///
/// # Errors
/// [`AppError`] `validation.invalid` con campo `detail`.
pub fn validate_report_detail(raw: Option<&str>) -> Result<Option<String>, AppError> {
    match raw {
        None => Ok(None),
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else if trimmed.chars().count() > MAX_DETAIL_CHARS {
                Err(AppError::validation(
                    "validation.invalid",
                    "el detalle supera los 1000 caracteres",
                    Some("detail".to_string()),
                ))
            } else {
                Ok(Some(trimmed.to_string()))
            }
        }
    }
}

/// Valida el `clientEventId` de una copia (recorta; 1..=128 caracteres).
///
/// # Errors
/// [`AppError`] `validation.invalid` con campo `clientEventId`.
pub fn validate_client_event_id(raw: &str) -> Result<String, AppError> {
    let event_id = raw.trim();
    if event_id.is_empty() || event_id.chars().count() > MAX_CLIENT_EVENT_ID_CHARS {
        Err(AppError::validation(
            "validation.invalid",
            "clientEventId inválido",
            Some("clientEventId".to_string()),
        ))
    } else {
        Ok(event_id.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code_field<T>(result: Result<T, AppError>) -> (String, Option<String>) {
        match result {
            Ok(_) => ("<ok>".to_string(), None),
            Err(error) => (error.code, error.field),
        }
    }

    #[test]
    fn normaliza_email_valido_sin_recortar() {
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
            assert_eq!(
                code_field(normalize_email(bad)),
                ("validation.email".to_string(), Some("email".to_string())),
                "email inválido aceptado: {bad}"
            );
        }
    }

    #[test]
    fn email_demasiado_largo_devuelve_validation_email() {
        let long = format!("{}@example.com", "a".repeat(250));
        assert_eq!(
            code_field(normalize_email(&long)),
            ("validation.email".to_string(), Some("email".to_string()))
        );
        assert_eq!(normalize_email_value(&long), Err(EmailError::TooLong));
    }

    #[test]
    fn acepta_password_fuerte_sin_mutarla() {
        assert_eq!(validate_password("Clave-Segura-2026!"), Ok(()));
        assert_eq!(validate_password("Ñandú—Verde—42x!"), Ok(()));
        // Con espacios alrededor sigue siendo válida (no se recorta): los
        // espacios no son símbolo pero la contraseña ya tiene `!`.
        assert_eq!(validate_password(" Clave-Segura-2026! "), Ok(()));
    }

    #[test]
    fn rechaza_password_debil_con_codigo_estable() {
        for (password, expected) in [
            ("corta", PasswordError::TooShort),
            ("CLAVE-SEGURA-2026!", PasswordError::MissingLowercase),
            ("clave-segura-2026!", PasswordError::MissingUppercase),
            ("Clave-Segura-Sin-Digito!", PasswordError::MissingDigit),
            ("Clave Segura 2026", PasswordError::MissingSymbol),
            ("Password123!", PasswordError::Common),
            ("Promptvault1!", PasswordError::Common),
        ] {
            assert_eq!(validate_password_value(password), Err(expected));
            assert_eq!(
                code_field(validate_password(password)),
                (
                    "validation.password".to_string(),
                    Some("password".to_string())
                )
            );
        }
        let too_long = format!("Aa1!{}", "x".repeat(130));
        assert_eq!(
            validate_password_value(&too_long),
            Err(PasswordError::TooLong)
        );
    }

    #[test]
    fn valida_tokens_y_ulids() {
        assert!(validate_opaque_token("abc").is_ok());
        assert_eq!(
            code_field(validate_opaque_token("")),
            ("auth.invalid_token".to_string(), Some("token".to_string()))
        );
        assert_eq!(
            code_field(validate_opaque_token(&"x".repeat(513))),
            ("auth.invalid_token".to_string(), Some("token".to_string()))
        );

        let ulid = crate::domain::sync::new_ulid();
        assert!(validate_ulid(&ulid, "localSyncId").is_ok());
        assert_eq!(
            code_field(validate_ulid("no-es-ulid", "localSyncId")),
            (
                "validation.invalid".to_string(),
                Some("localSyncId".to_string())
            )
        );
    }

    #[test]
    fn valida_version_number_como_entero_positivo() {
        assert_eq!(validate_version_number("1"), Ok(1));
        assert_eq!(
            validate_version_number(&i32::MAX.to_string()),
            Ok(i64::from(i32::MAX))
        );
        for bad in ["", "0", "-1", "abc", "2147483648"] {
            assert_eq!(
                code_field(validate_version_number(bad)),
                (
                    "validation.invalid".to_string(),
                    Some("versionNumber".to_string())
                ),
                "versionNumber inválido aceptado: {bad}"
            );
        }
    }

    #[test]
    fn valida_titulo_cuerpo_categoria_tags_y_licencia() {
        assert_eq!(validate_title("  Hola  "), Ok("Hola".to_string()));
        assert_eq!(
            code_field(validate_title(&"a".repeat(201))),
            ("validation.invalid".to_string(), Some("title".to_string()))
        );
        assert_eq!(
            code_field(validate_title("   ")),
            ("validation.invalid".to_string(), Some("title".to_string()))
        );

        // El cuerpo se sanea: se eliminan controles salvo \n y \t.
        assert_eq!(validate_body("a\u{0}b\nc\td"), Ok("ab\nc\td".to_string()));
        assert!(validate_body(" \n\t ").is_err());
        assert!(validate_body(&"a".repeat(MAX_BODY_BYTES + 1)).is_err());

        assert_eq!(validate_category(Some("  ")), Ok(None));
        assert_eq!(
            validate_category(Some("  Ideas  ")),
            Ok(Some("Ideas".to_string()))
        );
        assert!(validate_category(Some(&"c".repeat(121))).is_err());

        assert_eq!(
            validate_tags(&["  uno ".to_string(), "uno".to_string(), "dos".to_string()]),
            Ok(vec!["uno".to_string(), "dos".to_string()])
        );
        assert!(validate_tags(&["".to_string()]).is_err());
        assert!(validate_tags(&["x".repeat(65)]).is_err());
        let many: Vec<String> = (0..33).map(|i| format!("t{i}")).collect();
        assert!(validate_tags(&many).is_err());

        assert_eq!(validate_license("MIT"), Ok("MIT".to_string()));
        assert!(validate_license("WTFPL").is_err());
    }

    #[test]
    fn valida_reportes_y_copia() {
        assert_eq!(validate_report_reason(" spam "), Ok("spam".to_string()));
        assert!(validate_report_reason("inventado").is_err());
        assert_eq!(validate_report_detail(Some("  ")), Ok(None));
        assert_eq!(
            validate_report_detail(Some(" motivo ")),
            Ok(Some("motivo".to_string()))
        );
        assert!(validate_report_detail(Some(&"d".repeat(1001))).is_err());

        assert_eq!(
            validate_client_event_id("  evt-1 "),
            Ok("evt-1".to_string())
        );
        assert!(validate_client_event_id("   ").is_err());
        assert!(validate_client_event_id(&"e".repeat(129)).is_err());
    }

    #[test]
    fn device_id_acotado() {
        assert!(is_valid_device_id("01HZX-device_01"));
        assert!(!is_valid_device_id(""));
        assert!(!is_valid_device_id("con espacio"));
        assert!(!is_valid_device_id(&"a".repeat(129)));
    }
}
