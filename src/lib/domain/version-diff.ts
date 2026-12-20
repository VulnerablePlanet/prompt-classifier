/**
 * Diff de versiones de un prompt por líneas (LCS).
 *
 * Se usa para mostrar qué cambió entre una versión y la anterior. Antes de la
 * matriz LCS se recorta el prefijo y el sufijo comunes, y si el bloque central
 * excede `MAX_DP_LINES` se cae a un reemplazo completo del bloque para no
 * consumir memoria cuadrática con prompts de 32 KB.
 */

export type DiffLineType = 'same' | 'added' | 'removed';

export interface DiffLine {
  type: DiffLineType;
  text: string;
}

export interface DiffStats {
  added: number;
  removed: number;
}

/** Tope de líneas por lado para la matriz LCS (1201 × 1201 celdas). */
const MAX_DP_LINES = 1200;

const VERSION_KIND_KEYS: Readonly<Record<string, string>> = {
  initial: 'version.kind.initial',
  edit: 'version.kind.edit',
  restore: 'version.kind.restore',
  import: 'version.kind.import',
};

function splitLines(text: string): string[] {
  return text === '' ? [] : text.split('\n');
}

function lcsDiff(previous: readonly string[], next: readonly string[]): DiffLine[] {
  const rows = previous.length + 1;
  const cols = next.length + 1;
  const table = new Uint32Array(rows * cols);
  const at = (row: number, col: number): number => table[row * cols + col] ?? 0;

  for (let row = previous.length - 1; row >= 0; row -= 1) {
    for (let col = next.length - 1; col >= 0; col -= 1) {
      table[row * cols + col] =
        previous[row] === next[col]
          ? at(row + 1, col + 1) + 1
          : Math.max(at(row + 1, col), at(row, col + 1));
    }
  }

  const result: DiffLine[] = [];
  let row = 0;
  let col = 0;

  while (row < previous.length && col < next.length) {
    if (previous[row] === next[col]) {
      result.push({ type: 'same', text: previous[row] ?? '' });
      row += 1;
      col += 1;
    } else if (at(row + 1, col) >= at(row, col + 1)) {
      result.push({ type: 'removed', text: previous[row] ?? '' });
      row += 1;
    } else {
      result.push({ type: 'added', text: next[col] ?? '' });
      col += 1;
    }
  }

  while (row < previous.length) {
    result.push({ type: 'removed', text: previous[row] ?? '' });
    row += 1;
  }
  while (col < next.length) {
    result.push({ type: 'added', text: next[col] ?? '' });
    col += 1;
  }
  return result;
}

/** Diff línea a línea entre dos textos (sin línea fantasma para cadenas vacías). */
export function diffLines(previous: string, next: string): DiffLine[] {
  const before = splitLines(previous);
  const after = splitLines(next);

  let start = 0;
  while (start < before.length && start < after.length && before[start] === after[start]) {
    start += 1;
  }

  let endBefore = before.length;
  let endAfter = after.length;
  while (endBefore > start && endAfter > start && before[endBefore - 1] === after[endAfter - 1]) {
    endBefore -= 1;
    endAfter -= 1;
  }

  const prefix: DiffLine[] = before.slice(0, start).map((text) => ({ type: 'same', text }));
  const suffix: DiffLine[] = before.slice(endBefore).map((text) => ({ type: 'same', text }));
  const middleBefore = before.slice(start, endBefore);
  const middleAfter = after.slice(start, endAfter);

  let middle: DiffLine[];
  if (middleBefore.length === 0) {
    middle = middleAfter.map((text) => ({ type: 'added', text }));
  } else if (middleAfter.length === 0) {
    middle = middleBefore.map((text) => ({ type: 'removed', text }));
  } else if (middleBefore.length > MAX_DP_LINES || middleAfter.length > MAX_DP_LINES) {
    middle = [
      ...middleBefore.map((text): DiffLine => ({ type: 'removed', text })),
      ...middleAfter.map((text): DiffLine => ({ type: 'added', text })),
    ];
  } else {
    middle = lcsDiff(middleBefore, middleAfter);
  }

  return [...prefix, ...middle, ...suffix];
}

/** Cuenta líneas agregadas y eliminadas del diff. */
export function diffStats(lines: readonly DiffLine[]): DiffStats {
  let added = 0;
  let removed = 0;
  for (const line of lines) {
    if (line.type === 'added') added += 1;
    else if (line.type === 'removed') removed += 1;
  }
  return { added, removed };
}

/** Clave i18n para el `change_kind` inmutable del núcleo, o `null` si es desconocido. */
export function versionKindKey(changeKind: string): string | null {
  if (!Object.prototype.hasOwnProperty.call(VERSION_KIND_KEYS, changeKind)) return null;
  return VERSION_KIND_KEYS[changeKind] ?? null;
}
