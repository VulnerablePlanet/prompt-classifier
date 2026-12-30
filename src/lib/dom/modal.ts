/**
 * Comportamiento común de los diálogos modales (`use:modal`).
 *
 * Un solo lugar resuelve lo que `aria-modal` promete y no implementa: foco
 * inicial, Escape solo para el diálogo superior, bloqueo del desplazamiento de
 * fondo, diálogos inferiores inertes y devolución del foco al cerrar. El fondo
 * de la app lo marca inerte `AppShell` con su prop `inert`.
 */
import { tick } from 'svelte';
import type { Action } from 'svelte/action';

export interface ModalOptions {
  onEscape: () => void;
  /** Control que recibe el foco al abrir; por defecto, el propio diálogo. */
  initialFocus?: string;
  /** Destino del foco al cerrar si quien abrió el diálogo ya no existe. */
  fallbackFocus?: string;
}

interface OpenModal {
  node: HTMLElement;
  options: ModalOptions;
}

const stack: OpenModal[] = [];

function onKeydown(event: KeyboardEvent): void {
  // Durante la composición IME, Escape cancela la composición, no el diálogo.
  if (event.key !== 'Escape' || event.isComposing || event.defaultPrevented) return;
  const top = stack.at(-1);
  if (!top) return;
  event.preventDefault();
  top.options.onEscape();
}

function lockBackground(): void {
  const root = document.documentElement;
  // Compensa la barra de desplazamiento para que el fondo no salte.
  const scrollbar = window.innerWidth - root.clientWidth;
  root.style.overflow = 'hidden';
  if (scrollbar > 0) document.body.style.paddingInlineEnd = `${scrollbar}px`;
  window.addEventListener('keydown', onKeydown);
}

function unlockBackground(): void {
  document.documentElement.style.overflow = '';
  document.body.style.paddingInlineEnd = '';
  window.removeEventListener('keydown', onKeydown);
}

function focusInside({ node, options }: OpenModal): void {
  const target = options.initialFocus
    ? node.querySelector<HTMLElement>(options.initialFocus)
    : null;
  (target ?? node).focus();
}

export const modal: Action<HTMLElement, ModalOptions> = (node, options) => {
  const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  const entry: OpenModal = { node, options };

  const below = stack.at(-1);
  if (below) below.node.inert = true;
  else lockBackground();
  stack.push(entry);

  focusInside(entry);

  async function restoreFocus(): Promise<void> {
    // Tras el ciclo de render: el fondo ya dejó de estar inerte.
    await tick();
    const top = stack.at(-1);
    if (top) {
      if (opener?.isConnected && top.node.contains(opener)) opener.focus();
      else focusInside(top);
      return;
    }
    const usable = opener?.isConnected && opener !== document.body ? opener : null;
    const fallback = entry.options.fallbackFocus
      ? document.querySelector<HTMLElement>(entry.options.fallbackFocus)
      : null;
    (usable ?? fallback)?.focus({ preventScroll: usable !== null });
  }

  return {
    update(next) {
      entry.options = next;
    },
    destroy() {
      stack.splice(stack.indexOf(entry), 1);
      const top = stack.at(-1);
      if (top) top.node.inert = false;
      else unlockBackground();
      void restoreFocus();
    },
  };
};
