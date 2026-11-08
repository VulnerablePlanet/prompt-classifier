// @vitest-environment jsdom
/**
 * Tests de la tarjeta de resultado (CU-03).
 *
 * Lo crítico: el excerpt llega como segmentos de texto del usuario y debe
 * pintarse ESCAPADO; solo las coincidencias van envueltas en `<mark>`.
 */
import { render, screen } from '@testing-library/svelte';
import { beforeEach, describe, expect, it } from 'vitest';

import type { SearchHitDto } from '$lib/api/bindings';
import { setLocale } from '$lib/i18n';
import PromptCard from './PromptCard.svelte';

function hit(overrides: Partial<SearchHitDto> = {}): SearchHitDto {
  return {
    id: '1',
    title: 'Explicar lifetimes',
    excerpt: [
      { text: 'Cómo funcionan los ', matched: false },
      { text: 'lifetimes', matched: true },
      { text: ' <script>alert(1)</script>', matched: false },
    ],
    isFavorite: false,
    useCount: '12',
    updatedAt: '2026-10-02T12:00:00Z',
    ...overrides,
  };
}

describe('PromptCard', () => {
  beforeEach(() => {
    setLocale('es');
  });

  it('marca solo las coincidencias y escapa el marcado del usuario', () => {
    const { container } = render(PromptCard, { hit: hit() });

    const marks = container.querySelectorAll('mark');
    expect([...marks].map((mark) => mark.textContent)).toEqual(['lifetimes']);
    expect(container.querySelector('script')).toBeNull();
    expect(container.querySelector('.excerpt')?.textContent).toContain('<script>alert(1)</script>');
  });

  it('muestra el título como encabezado', () => {
    render(PromptCard, { hit: hit() });

    expect(screen.getByRole('heading', { level: 3 }).textContent).toContain('Explicar lifetimes');
  });

  it('anuncia el favorito con texto, no solo con la estrella', () => {
    render(PromptCard, { hit: hit({ isFavorite: true }) });

    expect(screen.getByRole('heading', { level: 3 }).textContent).toContain('Favorito:');
  });

  it('pluraliza los usos', () => {
    const { unmount } = render(PromptCard, { hit: hit({ useCount: '1' }) });
    expect(screen.getByText('1 uso')).toBeTruthy();
    unmount();

    render(PromptCard, { hit: hit({ useCount: '12' }) });
    expect(screen.getByText('12 usos')).toBeTruthy();
  });

  it('expone la fecha legible por máquina en <time datetime>', () => {
    const { container } = render(PromptCard, { hit: hit() });

    expect(container.querySelector('time')?.getAttribute('datetime')).toBe('2026-10-02T12:00:00Z');
  });
});
