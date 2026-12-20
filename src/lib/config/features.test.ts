import { describe, expect, it } from 'vitest';

import { FEATURE_FLAGS, isFeatureEnabled } from './features';

describe('feature flags', () => {
  it('el Modo Comunidad está apagado por defecto en v0.2.0', () => {
    expect(FEATURE_FLAGS.communityMode).toBe(false);
    expect(isFeatureEnabled('communityMode')).toBe(false);
  });

  it('el catálogo de flags es inmutable', () => {
    expect(Object.isFrozen(FEATURE_FLAGS)).toBe(true);
  });
});
