//! Modo Comunidad (D-39/D-41/D-42/D-43): cliente HTTP, sesión segura, sync y
//! catálogo. Todo el módulo está detrás de la feature `community`; sin ella el
//! crate compila y arranca en modo local sin dependencias de red.

pub mod apply;
pub mod dto;
pub mod http;
pub mod library;
pub mod service;
pub mod sync;
pub mod tokens;
pub mod validation;
pub mod wire;
