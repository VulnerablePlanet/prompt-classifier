// @vitest-environment jsdom
import { fireEvent, render, screen, within } from '@testing-library/svelte';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { PromptDetailDto, PromptVersionDto } from '$lib/api/bindings';
import { setLocale } from '$lib/i18n';
import PromptDetail from './PromptDetail.svelte';

function version(overrides: Partial<PromptVersionDto> = {}): PromptVersionDto {
  return {
    versionNumber: '1',
    title: 'Prompt 1',
    body: 'Cuerpo base',
    bodySize: '10',
    tokenEstimate: '3',
    changeKind: 'initial',
    editorNote: null,
    createdAt: '2026-10-02T12:00:00Z',
    ...overrides,
  };
}

function detail(overrides: Partial<PromptDetailDto> = {}): PromptDetailDto {
  return {
    id: '1',
    uuid: 'uuid-1',
    title: 'Prompt 1',
    body: 'Cuerpo base',
    categoryId: null,
    tags: [],
    currentVersionNumber: '1',
    status: 'active',
    isFavorite: false,
    useCount: '0',
    lastUsedAt: null,
    createdAt: '2026-10-02T12:00:00Z',
    updatedAt: '2026-10-02T12:00:00Z',
    versions: [version()],
    ...overrides,
  };
}

function renderDetail(overrides: Partial<PromptDetailDto> = {}) {
  const item = detail(overrides);
  const onCopy = vi.fn<(d: PromptDetailDto, body: string) => Promise<void>>(() =>
    Promise.resolve(),
  );
  const callbacks = {
    onClose: vi.fn(),
    onCopy,
    onToggleFavorite: vi.fn(() => Promise.resolve()),
    onSaveEdit: vi.fn(() => Promise.resolve(null)),
    onRestoreVersion: vi.fn(() => Promise.resolve()),
    onTrash: vi.fn(() => Promise.resolve()),
    onRestorePrompt: vi.fn(() => Promise.resolve()),
    onDeleteForever: vi.fn(() => Promise.resolve()),
  };
  render(PromptDetail, {
    detail: item,
    categories: [],
    categoryLabels: {},
    busy: false,
    ...callbacks,
  });
  return { item, ...callbacks };
}

describe('PromptDetail — variables', () => {
  beforeEach(() => {
    setLocale('es');
  });

  it('detecta variables y pide rellenarlas antes de copiar', async () => {
    const body = 'Escribe sobre {{tema}} para {{publico}}.';
    const { item, onCopy } = renderDetail({ body });

    expect(screen.getByText('Variables detectadas')).toBeTruthy();
    expect(screen.getByText('{{tema}}')).toBeTruthy();
    expect(screen.getByText('{{publico}}')).toBeTruthy();

    await fireEvent.click(screen.getByRole('button', { name: 'Copiar prompt' }));

    const fill = screen.getByRole('dialog', { name: 'Rellenar variables' });
    expect(onCopy).not.toHaveBeenCalled();

    await fireEvent.input(within(fill).getByLabelText('Valor para la variable tema'), {
      target: { value: 'Rust' },
    });

    expect(within(fill).getByText('Escribe sobre Rust para {{publico}}.')).toBeTruthy();

    await fireEvent.click(within(fill).getByRole('button', { name: 'Copiar prompt' }));

    expect(onCopy).toHaveBeenCalledWith(item, 'Escribe sobre Rust para {{publico}}.');
    expect(screen.queryByRole('dialog', { name: 'Rellenar variables' })).toBeNull();
  });

  it('copia directo cuando no hay variables', async () => {
    const { item, onCopy } = renderDetail({ body: 'Hola mundo' });

    expect(screen.queryByText('Variables detectadas')).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Copiar prompt' }));

    expect(onCopy).toHaveBeenCalledWith(item, 'Hola mundo');
  });
});

describe('PromptDetail — versiones', () => {
  beforeEach(() => {
    setLocale('es');
  });

  it('etiqueta el tipo de cambio y muestra el diff bajo demanda', async () => {
    const initial = version({
      versionNumber: '1',
      body: 'línea uno\nlínea vieja',
      changeKind: 'initial',
      createdAt: '2026-10-01T12:00:00Z',
    });
    const edited = version({
      versionNumber: '2',
      body: 'línea uno\nlínea nueva',
      changeKind: 'edit',
      createdAt: '2026-10-02T12:00:00Z',
    });
    renderDetail({
      body: edited.body,
      currentVersionNumber: '2',
      versions: [edited, initial],
    });

    expect(screen.getByText('Edición')).toBeTruthy();
    expect(screen.getByText('Versión inicial')).toBeTruthy();
    expect(screen.getByText('Actual')).toBeTruthy();

    await fireEvent.click(screen.getByRole('button', { name: 'Ver cambios' }));

    expect(screen.getByText('Cambios respecto a v1')).toBeTruthy();
    expect(screen.getByText('+1 / −1')).toBeTruthy();
    expect(screen.getByText('línea nueva')).toBeTruthy();
    expect(screen.getByText('línea vieja')).toBeTruthy();
    expect(screen.getByText('Línea agregada')).toBeTruthy();
    expect(screen.getByText('Línea eliminada')).toBeTruthy();

    await fireEvent.click(screen.getByRole('button', { name: 'Ocultar cambios' }));
    expect(screen.queryByText('Cambios respecto a v1')).toBeNull();
  });
});
