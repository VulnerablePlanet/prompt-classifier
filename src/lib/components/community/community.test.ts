// @vitest-environment jsdom
/** Pantallas de Comunidad: consentimiento previo, acceso y publicación. */
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { setLocale } from '$lib/i18n';
import { setCommunityConsent } from '$lib/stores/community-consent.svelte';

const { invoke } = vi.hoisted(() => ({
  invoke: vi.fn<(command: string, args?: unknown) => Promise<unknown>>(),
}));
vi.mock('$lib/config/features', () => ({ COMMUNITY_BUILD: true }));
vi.mock('@tauri-apps/api/core', () => ({ invoke, Channel: class {} }));

const { createCommunityStore, CommunityDialogs, CommunityScreen, ProfileScreen } =
  await import('./index');

const USER = {
  id: '01ARZ3NDEKTSV4RRFFQ69G5FAV',
  email: 'ana@example.com',
  emailVerified: true,
  createdAt: '2026-10-02T12:00:00Z',
};
const PROMPT = {
  id: '01ARZ3NDEKTSV4RRFFQ69G5FAC',
  title: '<b>Resumen</b>',
  excerpt: 'Resume el texto',
  authorName: 'Usuario 01ARZ3ND',
  tags: ['correo'],
  license: 'MIT',
  copyCount: '3',
  starCount: '7',
  publishedAt: '2026-10-02T12:00:00Z',
  viewer: { saved: true, starred: false, isAuthor: false },
};

let replies: Record<string, unknown>;

function store() {
  return createCommunityStore({ onToast: vi.fn(), onImported: vi.fn() });
}

describe('pantallas de comunidad', () => {
  beforeEach(() => {
    setLocale('es');
    setCommunityConsent(true);
    replies = {
      community_session_status: { authenticated: true },
      community_me: USER,
      community_list_prompts: { items: [PROMPT], nextCursor: null },
      community_list_collection: { items: [], nextCursor: null },
    };
    invoke.mockReset();
    invoke.mockImplementation((command) =>
      command in replies
        ? Promise.resolve(replies[command])
        : // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- Tauri rechaza con el AppError plano.
          Promise.reject({ kind: 'fatal', code: 'unexpected', message: command, field: null }),
    );
  });

  it('no llama a Rust hasta que la persona acepta conectar', async () => {
    setCommunityConsent(false);
    render(CommunityScreen, { store: store() });
    expect(invoke).not.toHaveBeenCalled();

    await fireEvent.click(screen.getByRole('button', { name: 'Conectar' }));
    expect(await screen.findByText('Resume el texto')).toBeTruthy();
  });

  it('muestra guardar y estrella por separado, con el título como texto plano', async () => {
    render(CommunityScreen, { store: store() });
    expect(await screen.findByRole('heading', { name: '<b>Resumen</b>' })).toBeTruthy();
    const save = screen.getByRole('button', { name: 'Guardar' });
    const star = screen.getByRole('button', { name: /^Estrella:\s*7$/ });
    expect(save.getAttribute('aria-pressed')).toBe('true');
    expect(star.getAttribute('aria-pressed')).toBe('false');
  });

  it('el perfil separa las tres listas y explica lo que ya no está', async () => {
    render(ProfileScreen, { store: store() });
    expect(await screen.findByText(/Aún no has publicado nada/)).toBeTruthy();

    replies.community_list_collection = {
      items: [
        { id: 'X', addedAt: '2026-10-02T12:00:00Z', status: 'unavailable', prompt: null },
        { id: PROMPT.id, addedAt: '2026-10-02T12:00:00Z', status: 'published', prompt: PROMPT },
      ],
      nextCursor: null,
    };
    await fireEvent.click(screen.getByRole('button', { name: 'Guardados' }));
    expect(await screen.findByText(/ya no está disponible/)).toBeTruthy();
    expect(invoke).toHaveBeenLastCalledWith('community_list_collection', {
      query: { collection: 'saved', cursor: null },
    });

    replies.community_set_mark = { saved: false, starred: false, starCount: '0' };
    await fireEvent.click(screen.getByRole('button', { name: 'Quitar de la lista' }));
    await waitFor(() => expect(screen.queryByText(/ya no está disponible/)).toBeNull());
  });

  it('crear cuenta lleva al código y, al verificar, entra sin repetir la contraseña', async () => {
    const community = store();
    render(CommunityDialogs, { store: community });
    community.openAccount('register');
    await fireEvent.input(await screen.findByLabelText('Correo electrónico'), {
      target: { value: 'ana@example.com' },
    });
    await fireEvent.input(screen.getByLabelText('Contraseña nueva'), {
      target: { value: 'ClaveSegura123!' },
    });
    replies.community_register = null;
    await fireEvent.submit(document.querySelector('form')!);

    const code = await screen.findByLabelText('Código recibido por correo');
    await waitFor(() => expect(document.activeElement).toBe(code));
    await fireEvent.input(code, { target: { value: ' abc ' } });
    replies.community_verify_email = null;
    replies.community_login = USER;
    await fireEvent.submit(document.querySelector('form')!);

    await waitFor(() => expect(community.session).toBe('signedIn'));
    expect(invoke).toHaveBeenCalledWith('community_verify_email', { input: { token: 'abc' } });
    expect(community.dialog).toBeNull();
  });

  it('publicar exige la declaración de derechos', async () => {
    const community = store();
    render(CommunityDialogs, { store: community });
    community.requestPublish({ id: '4', title: 'Mío' });
    await screen.findByRole('dialog', { name: 'Publicar en la comunidad' });

    await fireEvent.submit(document.querySelector('form')!);
    expect(await screen.findByText('Confírmalo para poder publicar.')).toBeTruthy();
    expect(invoke).not.toHaveBeenCalledWith('community_publish_local', expect.anything());

    replies.community_publish_local = PROMPT;
    await fireEvent.click(screen.getByRole('checkbox'));
    await fireEvent.submit(document.querySelector('form')!);
    await waitFor(() => expect(community.dialog).toBeNull());
    expect(invoke).toHaveBeenCalledWith('community_publish_local', {
      input: { promptId: '4', license: 'CC-BY-4.0' },
    });
  });
});
