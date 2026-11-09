// @vitest-environment jsdom
/**
 * Tests de integración de la pantalla principal contra un `api` simulado.
 *
 * Verifican lo que el usuario percibe (etiquetas accesibles, errores en línea,
 * avisos, paginación, idioma) y que el contrato enviado a Rust no cambie.
 */
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { CategoryDto, SearchHitDto } from '$lib/api/bindings';
import { setLocale } from '$lib/i18n';

const api = vi.hoisted(() => ({
  create: vi.fn<(input: unknown) => Promise<unknown>>(),
  search: vi.fn<(query: unknown) => Promise<unknown>>(),
  categories: vi.fn<() => Promise<unknown>>(),
  tags: vi.fn<() => Promise<unknown>>(),
}));

vi.mock('$lib/api/client', () => ({
  api: {
    prompt: {
      create: (input: unknown) => api.create(input),
      search: (query: unknown) => api.search(query),
    },
    category: { list: () => api.categories() },
    tag: { list: () => api.tags() },
  },
}));

const { default: App } = await import('./App.svelte');

function category(id: string, name: string, path: string): CategoryDto {
  return { id, uuid: id, name, parentId: null, path, sortOrder: '0' };
}

function hit(id: string): SearchHitDto {
  return {
    id,
    title: `Prompt ${id}`,
    excerpt: [{ text: 'cuerpo', matched: false }],
    isFavorite: false,
    useCount: '0',
    updatedAt: '2026-10-02T12:00:00Z',
  };
}

const ok = (value: unknown) => Promise.resolve({ ok: true, value });
const fail = (code: string, field: string | null = null) =>
  Promise.resolve({ ok: false, error: { kind: 'validation', code, message: code, field } });

function body(): HTMLTextAreaElement {
  return screen.getByLabelText<HTMLTextAreaElement>('Prompt');
}

async function type(element: HTMLElement, value: string): Promise<void> {
  await fireEvent.input(element, { target: { value } });
}

describe('App', () => {
  beforeEach(() => {
    localStorage.clear();
    setLocale('es');
    api.create.mockReset().mockImplementation(() => ok({ id: '9' }));
    api.search.mockReset().mockImplementation(() => ok({ items: [], hasMore: false }));
    api.categories
      .mockReset()
      .mockImplementation(() =>
        ok([category('1', 'Desarrollo', '/1/'), category('3', 'Rust', '/1/3/')]),
      );
    api.tags.mockReset().mockImplementation(() =>
      ok([
        { id: '1', name: 'rust', useCount: '3' },
        { id: '2', name: 'tokio', useCount: '1' },
      ]),
    );
  });

  afterEach(() => {
    setLocale('es');
  });

  describe('formulario', () => {
    it('arranca en "Sin categoría" y muestra la jerarquía con nombres', async () => {
      render(App);

      const select = screen.getByLabelText<HTMLSelectElement>('Categoría');
      await screen.findByRole('option', { name: 'Desarrollo › Rust' });
      expect(select.selectedOptions[0]?.textContent).toBe('Sin categoría');
    });

    it('un cuerpo vacío se rechaza en línea, sin llamar al backend', async () => {
      render(App);

      await fireEvent.click(screen.getByRole('button', { name: 'Guardar prompt' }));

      expect(screen.getByText('El cuerpo del prompt no puede estar vacío.')).toBeTruthy();
      expect(body().getAttribute('aria-invalid')).toBe('true');
      expect(body().getAttribute('aria-describedby')).toBe('prompt-body-error');
      expect(document.activeElement).toBe(body());
      expect(api.create).not.toHaveBeenCalled();
    });

    it('guarda con el contrato de siempre y limpia el formulario', async () => {
      render(App);
      await screen.findByRole('option', { name: 'Desarrollo › Rust' });

      await type(body(), 'Explica los traits');
      await fireEvent.change(screen.getByLabelText('Categoría'), { target: { value: '3' } });
      await fireEvent.click(screen.getByRole('button', { name: 'rust' }));
      await fireEvent.click(screen.getByRole('button', { name: 'Guardar prompt' }));

      await screen.findByText('Prompt guardado');
      expect(api.create).toHaveBeenCalledWith({
        title: null,
        body: 'Explica los traits',
        tags: ['rust'],
        categoryId: '3',
        source: 'editor',
      });
      expect(body().value).toBe('');
      // Las sugerencias se recargan: el vocabulario pudo crecer.
      expect(api.tags).toHaveBeenCalledTimes(2);
    });

    it('los chips se marcan y desmarcan', async () => {
      render(App);
      const chip = await screen.findByRole('button', { name: 'tokio' });
      const tags = screen.getByLabelText<HTMLInputElement>('Etiquetas');

      await fireEvent.click(chip);
      expect(chip.getAttribute('aria-pressed')).toBe('true');
      expect(tags.value).toBe('tokio');

      await fireEvent.click(chip);
      expect(chip.getAttribute('aria-pressed')).toBe('false');
      expect(tags.value).toBe('');
    });

    it('Ctrl + Enter en el cuerpo guarda', async () => {
      render(App);
      await type(body(), 'atajo');

      await fireEvent.keyDown(body(), { key: 'Enter', ctrlKey: true });

      await waitFor(() => expect(api.create).toHaveBeenCalledTimes(1));
    });

    it('lleva un error del backend con campo al campo correspondiente', async () => {
      api.create.mockImplementation(() => fail('tag.too_many', 'tags'));
      render(App);
      await type(body(), 'x');

      await fireEvent.click(screen.getByRole('button', { name: 'Guardar prompt' }));

      await screen.findByText('Un prompt no puede tener más de 32 etiquetas.');
      expect(screen.getByLabelText('Etiquetas').getAttribute('aria-invalid')).toBe('true');
    });

    it('un error sin campo va a un aviso que solo se cierra a mano', async () => {
      api.create.mockImplementation(() => fail('storage.error'));
      render(App);
      await type(body(), 'x');

      await fireEvent.click(screen.getByRole('button', { name: 'Guardar prompt' }));

      const alert = await screen.findByRole('alert');
      expect(alert.textContent).toContain('No se pudo acceder a la base de datos local.');
      await fireEvent.click(screen.getByRole('button', { name: 'Cerrar aviso' }));
      expect(screen.queryByRole('alert')).toBeNull();
    });
  });

  describe('búsqueda', () => {
    it('distingue "sin buscar", "buscando" y el número de resultados', async () => {
      api.search.mockImplementation(() => ok({ items: [hit('1')], hasMore: false }));
      render(App);
      const status = screen.getByRole('status');
      expect(status.textContent).toBe('Escribe para buscar entre tus prompts.');

      await type(screen.getByRole('searchbox', { name: 'Buscar' }), 'rust');
      expect(status.textContent).toBe('Buscando…');

      await waitFor(() => expect(status.textContent).toBe('1 resultado'));
      expect(screen.getAllByRole('listitem')).toHaveLength(1);
    });

    it('"cargar más" pide la página siguiente y la agrega', async () => {
      api.search
        .mockImplementationOnce(() => ok({ items: [hit('1'), hit('2')], hasMore: true }))
        .mockImplementationOnce(() => ok({ items: [hit('3')], hasMore: false }));
      render(App);
      await type(screen.getByRole('searchbox'), 'rust');
      const more = await screen.findByRole('button', { name: 'Cargar más resultados' });
      expect(screen.getByRole('status').textContent).toBe('Mostrando 2 resultados; hay más');

      await fireEvent.click(more);

      await waitFor(() => expect(screen.getAllByRole('listitem')).toHaveLength(3));
      expect(api.search).toHaveBeenLastCalledWith({ text: 'rust', limit: '50', offset: '2' });
      expect(screen.queryByRole('button', { name: 'Cargar más resultados' })).toBeNull();
    });
  });

  describe('idioma', () => {
    it('cambia la UI en caliente, incluidos los errores ya visibles', async () => {
      render(App);
      await fireEvent.click(screen.getByRole('button', { name: 'Guardar prompt' }));

      await fireEvent.change(screen.getByLabelText('Idioma'), { target: { value: 'en' } });

      expect(screen.getByRole('heading', { level: 2, name: 'New prompt' })).toBeTruthy();
      expect(screen.getByText('The prompt body cannot be empty.')).toBeTruthy();
      expect(document.documentElement.lang).toBe('en');
    });
  });
});
