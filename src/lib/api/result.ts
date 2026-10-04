/**
 * Tipo `Result` del frontend (D-19).
 *
 * El error es un valor, no una excepción: nunca se usa try/catch como flujo
 * de control. Toda llamada IPC devuelve esto.
 */
export type Result<T, E> = { ok: true; value: T } | { ok: false; error: E };
