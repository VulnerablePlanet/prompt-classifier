/**
 * Consentimiento para conectar con el servidor de la comunidad (ADR-044).
 *
 * Sin él la app no abre ninguna conexión de comunidad. Es un dato local del
 * dispositivo, igual que el idioma y el tema.
 */
const STORAGE_KEY = 'promptvault.community.optIn';

function read(): boolean {
  try {
    return globalThis.localStorage?.getItem(STORAGE_KEY) === 'true';
  } catch {
    return false;
  }
}

const consent = $state({ granted: read() });

export function hasCommunityConsent(): boolean {
  return consent.granted;
}

export function setCommunityConsent(granted: boolean): void {
  consent.granted = granted;
  try {
    globalThis.localStorage?.setItem(STORAGE_KEY, String(granted));
  } catch {
    // Almacenamiento bloqueado: vale para esta sesión y se volverá a preguntar.
  }
}
