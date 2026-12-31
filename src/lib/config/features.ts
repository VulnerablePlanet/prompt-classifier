/**
 * Feature flags de producto (ADR-039).
 *
 * `communityMode` permanece apagado en v0.2.0: el modo local no abre ninguna
 * conexión de red nueva (solo el updater opt-in de escritorio). El flag se
 * enciende en compilación (`vite --mode community`, junto a la feature
 * `community` de Cargo) cuando existan backend desplegado, privacidad v2
 * publicada y moderación operativa (Fase 3).
 */
export type FeatureFlag = 'communityMode';

/**
 * Constante plegable por el empaquetador: en la build normal, el código (y el
 * `import()` diferido) de Comunidad ni siquiera llega al paquete.
 */
export const COMMUNITY_BUILD = import.meta.env.MODE === 'community';

const FLAGS: Record<FeatureFlag, boolean> = {
  communityMode: COMMUNITY_BUILD,
};

export const FEATURE_FLAGS: Readonly<Record<FeatureFlag, boolean>> = Object.freeze(FLAGS);

/** Devuelve si un flag está activo. Desconocidos son `false` por defecto. */
export function isFeatureEnabled(flag: FeatureFlag): boolean {
  return FEATURE_FLAGS[flag] === true;
}
