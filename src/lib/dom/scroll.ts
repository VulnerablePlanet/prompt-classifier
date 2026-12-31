/**
 * Desplazamiento entre las secciones del documento único (ADR-038).
 *
 * El margen bajo las barras fijas lo define `scroll-padding` en `app.css`.
 */

function prefersReducedMotion(): boolean {
  return globalThis.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false;
}

/**
 * Lleva `target` a la vista y mueve el foco a su encabezado. Un `behavior`
 * explícito en JS ignora el `scroll-behavior` de CSS, así que la preferencia de
 * movimiento reducido se consulta aquí.
 */
export function revealSection(target: HTMLElement | null, heading: HTMLElement | null): void {
  if (typeof target?.scrollIntoView === 'function') {
    target.scrollIntoView({
      behavior: prefersReducedMotion() ? 'auto' : 'smooth',
      block: 'start',
    });
  }
  heading?.focus({ preventScroll: true });
}

/** Fracción del alto visible a partir de la cual una sección pasa a ser la activa. */
const ACTIVE_LINE = 0.35;
/** Sin eventos de scroll durante este tiempo, el desplazamiento se da por terminado. */
const SCROLL_IDLE_MS = 150;

export interface ScrollSpy {
  /** Ignora el desplazamiento programático hasta que se detenga. */
  hold: () => void;
  dispose: () => void;
}

/** Informa qué sección se está leyendo mientras el usuario se desplaza. */
export function createScrollSpy<Id extends string>(
  sections: readonly { id: Id; elementId: string }[],
  onChange: (id: Id) => void,
): ScrollSpy {
  let held = false;
  let frame = 0;
  let idle: ReturnType<typeof setTimeout> | undefined;

  function measure(): void {
    frame = 0;
    const root = document.documentElement;
    const atEnd =
      window.scrollY > 0 && window.scrollY + window.innerHeight >= root.scrollHeight - 2;
    const line = atEnd ? Number.POSITIVE_INFINITY : window.innerHeight * ACTIVE_LINE;
    let current: Id | undefined;
    for (const { id, elementId } of sections) {
      const element = document.getElementById(elementId);
      if (!element) continue;
      if (current === undefined || element.getBoundingClientRect().top <= line) current = id;
    }
    if (current !== undefined) onChange(current);
  }

  function release(): void {
    clearTimeout(idle);
    idle = setTimeout(() => (held = false), SCROLL_IDLE_MS);
  }

  function onScroll(): void {
    if (held) {
      release();
      return;
    }
    frame ||= requestAnimationFrame(measure);
  }

  window.addEventListener('scroll', onScroll, { passive: true });

  return {
    hold() {
      held = true;
      release();
    },
    dispose() {
      window.removeEventListener('scroll', onScroll);
      cancelAnimationFrame(frame);
      clearTimeout(idle);
    },
  };
}
