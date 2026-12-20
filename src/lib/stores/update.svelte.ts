/**
 * Store de actualizaciones in-app (escritorio; en Android/iOS no hay updater).
 *
 * Encapsula el plugin oficial de Tauri (`plugin-updater` + `plugin-process`)
 * detrás de un estado observable por la UI. Reglas de producto:
 * - la comprobación automática al iniciar es silenciosa y NUNCA instala sola:
 *   solo avisa que hay una versión nueva;
 * - instalar y reiniciar son acciones explícitas del usuario;
 * - en Android/iOS el updater no existe: se oculta la UI y se enlaza a Releases.
 *
 * La preferencia de auto-búsqueda y la marca de última comprobación viven en
 * `localStorage` (dato local del dispositivo, RNF-02).
 */
import { check, type DownloadEvent, type Update } from '@tauri-apps/plugin-updater';
import { relaunch } from '@tauri-apps/plugin-process';
import { openUrl } from '@tauri-apps/plugin-opener';

export type UpdatePhase =
  | 'idle'
  | 'checking'
  | 'up-to-date'
  | 'available'
  | 'downloading'
  | 'installing'
  | 'restart'
  | 'error';

export type UpdateErrorKey =
  'ui.update_error_check' | 'ui.update_error_install' | 'ui.update_error_restart';

/** Metadatos públicos de la actualización anunciada por el endpoint. */
export interface UpdateNotice {
  version: string;
  currentVersion: string;
  date: string | null;
  body: string | null;
}

/** Avance de la descarga en bytes (y porcentaje si el servidor lo permite). */
export interface UpdateProgress {
  downloaded: number;
  total: number | null;
  percent: number | null;
}

/** Página de releases para usuarios de plataformas sin updater in-app. */
export const RELEASES_URL = 'https://github.com/VulnerablePlanet/prompt-classifier/releases/latest';

/** Clave local con la preferencia de comprobación automática (`'1'`/`'0'`). */
export const AUTO_CHECK_STORAGE_KEY = 'promptvault.updates.auto';

/** Clave local con el instante (epoch ms) de la última comprobación exitosa. */
export const LAST_CHECK_STORAGE_KEY = 'promptvault.updates.lastCheck';

/** Como máximo una comprobación automática cada 24 h por dispositivo. */
export const AUTO_CHECK_INTERVAL_MS = 24 * 60 * 60 * 1000;

/** La comprobación no debe colgar el aviso de inicio si la red no responde. */
const CHECK_TIMEOUT_MS = 15_000;

export interface UpdateStoreOptions {
  /** Plataforma de Tauri (`windows`, `macos`, `linux`, `android`, `ios`). */
  platform?: string;
  /** Reloj inyectable para los tests de la ventana de 24 h. */
  now?: () => number;
}

function readStored(key: string): string | null {
  try {
    return globalThis.localStorage?.getItem(key) ?? null;
  } catch {
    return null;
  }
}

function writeStored(key: string, value: string): void {
  try {
    globalThis.localStorage?.setItem(key, value);
  } catch {
    // Almacenamiento bloqueado o lleno: la preferencia no persiste, la UI sí.
  }
}

async function closeQuietly(update: Update): Promise<void> {
  try {
    await update.close();
  } catch {
    // El recurso ya pudo ser liberado del lado de Rust.
  }
}

export function createUpdateStore(options: UpdateStoreOptions = {}) {
  const platform = String(options.platform ?? import.meta.env.TAURI_ENV_PLATFORM ?? '');
  const now = options.now ?? Date.now;
  // El updater de Tauri solo existe en escritorio (Linux, macOS y Windows).
  const supported = platform !== 'android' && platform !== 'ios';

  let autoCheck = $state(readStored(AUTO_CHECK_STORAGE_KEY) !== '0');
  let phase = $state<UpdatePhase>('idle');
  let errorKey = $state<UpdateErrorKey | null>(null);
  let notice = $state<UpdateNotice | null>(null);
  let progress = $state<UpdateProgress>({ downloaded: 0, total: null, percent: null });
  let noticeDismissed = $state(false);

  /** Recurso `Update` vivo en Rust; se libera con `close()` al reemplazarlo. */
  let pending: Update | null = null;
  let checkInFlight: Promise<void> | null = null;
  let restartInFlight = false;
  let disposed = false;

  function persistAutoCheck(enabled: boolean): void {
    autoCheck = enabled;
    writeStored(AUTO_CHECK_STORAGE_KEY, enabled ? '1' : '0');
  }

  function rememberCheck(): void {
    writeStored(LAST_CHECK_STORAGE_KEY, String(now()));
  }

  function releasePending(): void {
    const previous = pending;
    pending = null;
    if (previous) void closeQuietly(previous);
  }

  async function doCheck(startupCheck: boolean): Promise<void> {
    if (disposed) return;
    phase = 'checking';
    errorKey = null;
    notice = null;
    noticeDismissed = !startupCheck;
    progress = { downloaded: 0, total: null, percent: null };
    releasePending();

    let found: Update | null;
    try {
      found = await check({ timeout: CHECK_TIMEOUT_MS });
    } catch {
      if (disposed) return;
      phase = 'error';
      errorKey = 'ui.update_error_check';
      return;
    }

    if (disposed) {
      if (found) void closeQuietly(found);
      return;
    }

    rememberCheck();
    if (!found) {
      phase = 'up-to-date';
      return;
    }

    pending = found;
    notice = {
      version: found.version,
      currentVersion: found.currentVersion,
      date: found.date ?? null,
      body: found.body ?? null,
    };
    phase = 'available';
  }

  function runCheck(startupCheck: boolean): Promise<void> {
    if (!supported || disposed) return Promise.resolve();
    checkInFlight ??= doCheck(startupCheck).finally(() => {
      checkInFlight = null;
    });
    return checkInFlight;
  }

  /** Durante descarga/instalación no se reemplaza el recurso `Update` vivo. */
  function isInstalling(): boolean {
    return phase === 'downloading' || phase === 'installing';
  }

  /**
   * Comprobación de arranque: no bloquea la UI y se saltea si el usuario la
   * desactivó o si ya hubo una comprobación exitosa en las últimas 24 h.
   */
  async function startup(): Promise<void> {
    if (!supported || disposed || !autoCheck || isInstalling()) return;
    const last = Number(readStored(LAST_CHECK_STORAGE_KEY));
    if (Number.isFinite(last) && last > 0 && now() - last < AUTO_CHECK_INTERVAL_MS) return;
    await runCheck(true);
  }

  /** Comprobación manual desde Ajustes: siempre consulta el endpoint. */
  async function checkNow(): Promise<void> {
    if (!supported || disposed || isInstalling()) return;
    await runCheck(false);
  }

  /**
   * Descarga e instala la actualización anunciada, siempre por acción del
   * usuario. En macOS/Linux la instalación termina en `restart` (espera el
   * reinicio explícito); en Windows el instalador cierra la app durante el
   * proceso, como documenta el plugin.
   */
  async function install(): Promise<void> {
    if (!supported || disposed || !pending) return;
    if (phase !== 'available' && phase !== 'error') return;
    const update = pending;
    phase = 'downloading';
    errorKey = null;
    progress = { downloaded: 0, total: null, percent: null };

    try {
      await update.downloadAndInstall((event: DownloadEvent) => {
        if (disposed) return;
        if (event.event === 'Started') {
          const total = event.data.contentLength ?? null;
          progress = { downloaded: 0, total, percent: total ? 0 : null };
        } else if (event.event === 'Progress') {
          const downloaded = progress.downloaded + event.data.chunkLength;
          const total = progress.total;
          const percent =
            total && total > 0 ? Math.min(100, Math.floor((downloaded / total) * 100)) : null;
          progress = { downloaded, total, percent };
        } else {
          phase = 'installing';
          if (progress.total !== null) progress = { ...progress, percent: 100 };
        }
      });
    } catch {
      if (disposed) return;
      phase = 'error';
      errorKey = 'ui.update_error_install';
      return;
    }

    if (disposed) return;
    phase = 'restart';
    errorKey = null;
  }

  /** Reinicia la app para aplicar la versión ya instalada. */
  async function restart(): Promise<void> {
    if (!supported || disposed || phase !== 'restart' || restartInFlight) return;
    restartInFlight = true;
    errorKey = null;
    try {
      await relaunch();
    } catch {
      if (!disposed) errorKey = 'ui.update_error_restart';
    } finally {
      restartInFlight = false;
    }
  }

  function dismissNotice(): void {
    noticeDismissed = true;
  }

  /** Abre la página de releases en el navegador del sistema (Android/iOS). */
  async function openReleases(): Promise<void> {
    try {
      await openUrl(RELEASES_URL);
    } catch {
      // Sin navegador del sistema disponible: no hay estado que romper.
    }
  }

  /** Impide escrituras tardías y libera el recurso del updater en Rust. */
  function dispose(): void {
    disposed = true;
    releasePending();
  }

  return {
    get supported(): boolean {
      return supported;
    },
    get autoCheck(): boolean {
      return autoCheck;
    },
    get phase(): UpdatePhase {
      return phase;
    },
    get errorKey(): UpdateErrorKey | null {
      return errorKey;
    },
    get notice(): UpdateNotice | null {
      return notice;
    },
    get progress(): UpdateProgress {
      return progress;
    },
    /** `true` solo para el aviso de inicio de una actualización disponible. */
    get notify(): boolean {
      return supported && phase === 'available' && notice !== null && !noticeDismissed;
    },
    setAutoCheck: persistAutoCheck,
    startup,
    checkNow,
    install,
    restart,
    dismissNotice,
    openReleases,
    dispose,
  };
}
