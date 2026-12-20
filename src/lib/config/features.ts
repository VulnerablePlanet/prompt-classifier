/**
 * Feature flags de producto (ADR-039).
 *
 * `communityMode` permanece apagado en v0.2.0: el modo local no abre ninguna
 * conexión de red nueva (solo el updater opt-in de escritorio). El flag se
 * enciende en compilación cuando existan backend desplegado, privacidad v2
 * publicada y moderación operativa (Fase 3).
 */
export type FeatureFlag = 'communityMode';

const FLAGS: Record<FeatureFlag, boolean> = {
  communityMode: false,
};

export const FEATURE_FLAGS: Readonly<Record<FeatureFlag, boolean>> = Object.freeze(FLAGS);

/** Devuelve si un flag está activo. Desconocidos son `false` por defecto. */
export function isFeatureEnabled(flag: FeatureFlag): boolean {
  return FEATURE_FLAGS[flag] === true;
}
