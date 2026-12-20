# Modelo de amenazas — PromptVault (modo local + Modo Comunidad opt-in)

- **Versión**: 1.0 (Fase 0)
- **Fecha**: 2026-12-19
- **Alcance**: app de escritorio/móvil (Tauri 2 + Svelte 5 + Rust), backend
  futuro `/v1` (Rust + Axum + SQLx + PostgreSQL) y canal de actualizaciones.
- **Referencias**: ADR-038 a ADR-044, `PRIVACY.md` v2.

## 1. Activos

| Activo                      | Dónde vive                              | Impacto si se compromete                             |
| --------------------------- | --------------------------------------- | ---------------------------------------------------- |
| Prompts y versiones locales | SQLite en el dispositivo                | Confidencialidad/integridad del trabajo del usuario  |
| Respaldos JSON              | Dispositivo del usuario / nube personal | Igual que arriba; el usuario decide dónde guardarlos |
| Credenciales de cuenta      | Argon2id en PostgreSQL                  | Toma de cuentas y acceso a prompts sincronizados     |
| Access/refresh tokens       | Almacén seguro del SO                   | Suplantación de sesión                               |
| Prompts comunitarios        | PostgreSQL + CDN/API `/v1`              | Contenido abusivo, XSS, spam, derechos de autor      |
| Claves de firma del updater | Fuera del repo (CI/secretos)            | Distribución de binario malicioso                    |
| Logs y métricas             | Servidor / CI                           | Fuga de datos personales o prompts                   |

## 2. Actores y fronteras de confianza

1. **Usuario local**: único dueño del dispositivo; no confía en la red.
2. **Usuario comunitario autenticado**: puede sincronizar y publicar; es
   potencialmente malicioso (spam, contenido abusivo, scraping).
3. **Atacante anónimo de red**: intenta credential stuffing, fuerza bruta,
   enumeración de emails, abuso de endpoints.
4. **Contenido de terceros**: prompts comunitarios, títulos, etiquetas,
   excerptos y respaldos importados; **nunca es código confiable**.
5. **Proveedores**: hosting, PostgreSQL gestionado, email transaccional y
   GitHub Releases (updater). Fronteras externas con mínimo privilegio.

Fronteras:

- WebView (JS/Svelte) ↔ núcleo Rust (IPC tipado, D-18) ↔ red/servidor.
- App local ↔ backend `/v1` (solo con Modo Comunidad activo, D-39).
- Backend ↔ PostgreSQL; backend ↔ proveedor de email.

## 3. Flujos y garantías clave

- **Modo local**: sin llamadas de red salientes salvo la comprobación de
  actualizaciones opt-in de escritorio. El flag `communityMode` está apagado
  por defecto.
- **WebView sin secretos**: los tokens de sesión solo existen en Rust y en el
  almacén seguro del SO; nunca se serializan por IPC.
- **Renderizado**: todo texto del usuario se interpola en Svelte (escapado);
  `{@html}` está prohibido en la UI y el excerpt viaja como segmentos (D-37).
- **Actualizaciones**: firmadas; se verifica la firma antes de instalar y la
  instalación requiere confirmación explícita.

## 4. Amenazas y controles

| ID   | Amenaza                                         | Vector                                   | Control                                                                                                                  | Riesgo residual                       |
| ---- | ----------------------------------------------- | ---------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ | ------------------------------------- |
| T-01 | XSS almacenado en prompt/excerpt                | Cuerpo o título con HTML/JS              | Sin `{@html}`; excerpt por segmentos; CSP de Tauri; revisión de lint                                                     | Bajo                                  |
| T-02 | XSS en contenido comunitario                    | Prompts públicos con HTML                | Renderizado como texto plano, nunca `{@html}`; sin recursos remotos embebidos                                            | Bajo                                  |
| T-03 | Robo de tokens                                  | Acceso al WebView, logs o `localStorage` | Tokens solo en Rust + almacén seguro del SO; `Cache-Control: no-store`; sin tokens en logs                               | Bajo-Medio                            |
| T-04 | Fuerza bruta / credential stuffing              | `/v1/auth/login`                         | Argon2id, rate limit por IP/cuenta, backoff, bloqueo temporal, verificación de contraseñas comunes, respuestas uniformes | Medio                                 |
| T-05 | Enumeración de cuentas                          | Registro/recuperación                    | Respuestas genéricas y tiempos homogéneos                                                                                | Bajo                                  |
| T-06 | Contraseña débil                                | Registro                                 | Política 12+ con clases y lista de comunes, validada en cliente y servidor                                               | Bajo-Medio                            |
| T-07 | Reutilización de refresh robado                 | Replay de refresh token                  | Rotación opaca, hash SHA-256 en DB, detección de reutilización → revocar familia, expiración                             | Bajo                                  |
| T-08 | IDOR / escalada horizontal                      | `/v1/sync`, `/v1/community/prompts/{id}` | Autorización por `user_id` en cada query; IDs públicos opacos (ULID); tests de autorización                              | Bajo                                  |
| T-09 | Inyección SQL                                   | Filtros de búsqueda comunitaria          | SQLx con queries parametrizadas; sin concatenación                                                                       | Bajo                                  |
| T-10 | Spam / abuso del catálogo                       | Publicaciones masivas                    | Cuotas por cuenta/día, rate limit, detección de duplicados, reportes + ocultación preventiva                             | Medio                                 |
| T-11 | Contenido abusivo / ilegal                      | Prompts públicos                         | Post-moderación con reportes, `moderation_actions`, `audit_events`, retirada rápida                                      | Medio                                 |
| T-12 | Pérdida de ediciones en sync                    | Conflicto de cuerpos                     | Versiones inmutables (unión), LWW solo metadatos, resolución manual si ambos cuerpos divergen                            | Bajo                                  |
| T-13 | Borrado silencioso malicioso                    | Tombstone manipulado                     | `rev` monótono del servidor, autorización, tombstones auditables                                                         | Bajo                                  |
| T-14 | Fuga de prompts en logs                         | Tracing de servidor/cliente              | Política de no loguear cuerpos, tokens ni contraseñas; revisión en code review                                           | Bajo                                  |
| T-15 | Suplantación de actualización                   | MITM / release comprometido              | TLS, firma Ed25519/minisign del updater, `latest.json` en GitHub Releases, verificación de firma                         | Bajo                                  |
| T-16 | Respaldo JSON malicioso al importar             | Archivo manipulado                       | Validación de esquema, límites de tamaño, árbol de categorías, transacción e idempotencia                                | Bajo                                  |
| T-17 | Prompt comunitario malicioso (prompt injection) | Contenido que engaña a un LLM            | PromptVault no ejecuta prompts; solo los almacena/copia; se muestra aviso de contenido de terceros                       | Aceptado (fuera de control de la app) |
| T-18 | Borrado de cuenta incompleto                    | Datos públicos o logs                    | Exportación/eliminación documentada; anonimización de autor en snapshots públicos; tombstones mínimos                    | Bajo                                  |
| T-19 | Agotamiento de recursos (DoS)                   | Cargas grandes, sync masivo              | Límites de cuerpo (32 KB local, límites HTTP), paginación por lotes, timeouts, rate limiting                             | Medio                                 |
| T-20 | Dependencias comprometidas                      | Crate/npm malicioso                      | Lockfiles, auditoría en CI, mínimo de dependencias, revisión de actualizaciones                                          | Medio                                 |

## 5. Requisitos de verificación antes de la Fase 3

- [ ] Tests de autorización por recurso (IDOR) en cada endpoint `/v1`.
- [ ] Tests de rate limiting/backoff y de rotación/reutilización de refresh.
- [ ] Escaneo de secretos y de dependencias en CI (`cargo audit`, `pnpm audit`).
- [ ] Revisión de logs para confirmar ausencia de cuerpos/tokens/contraseñas.
- [ ] Pruebas de contrato contra `docs/api/openapi.yaml`.
- [ ] Política de privacidad v2 revisada y proveedores de hosting/email
      definidos.
- [ ] Cifrado en tránsito (TLS/HSTS) y en reposo del PostgreSQL gestionado.
- [ ] Backup y restauración del servidor probados con cifrado.

## 6. Riesgos aceptados y pendientes

- Los prompts comunitarios pueden contener instrucciones maliciosas para
  modelos de IA; la app no los ejecuta y la moderación cubre abuso, no la
  calidad semántica.
- El dispositivo del usuario no está cifrado por la app en esta fase (bóveda
  cifrada y bloqueo por PIN quedan fuera de alcance).
- El proveedor de hosting, el de email y los plazos de retención quedan
  pendientes de decisión antes de habilitar el Modo Comunidad.
