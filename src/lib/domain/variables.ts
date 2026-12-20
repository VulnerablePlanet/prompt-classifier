/**
 * Variables de plantilla para prompts (`{{nombre}}`).
 *
 * Módulo puro y sin dependencias: lo usan el editor (vista previa), el detalle
 * y la hoja de relleno antes de copiar. Los marcadores con llaves simples
 * (`{texto}`) o JSON no se tocan para no romper prompts técnicos.
 */

/** Nombre de variable: letra/guion bajo inicial, luego letras, dígitos, `_ . -`. */
const VARIABLE_PATTERN = /\{\{[ \t]*([\p{L}_][\p{L}\p{N}_.-]*)[ \t]*\}\}/gu;

/** Devuelve los nombres únicos de variable en orden de primera aparición. */
export function extractVariables(body: string): string[] {
  const seen = new Set<string>();
  const names: string[] = [];
  for (const match of body.matchAll(VARIABLE_PATTERN)) {
    const name = match[1];
    if (name !== undefined && !seen.has(name)) {
      seen.add(name);
      names.push(name);
    }
  }
  return names;
}

/**
 * Sustituye los marcadores cuyos nombres estén en `values`.
 *
 * Un valor presente (aunque sea cadena vacía) reemplaza el marcador; uno
 * ausente conserva `{{variable}}` intacto para que copiar sin rellenar no
 * borre silenciosamente partes del prompt. La sustitución usa función, así que
 * caracteres como `$&` en el valor no se interpretan.
 */
export function compilePrompt(body: string, values: Readonly<Record<string, string>>): string {
  return body.replace(VARIABLE_PATTERN, (placeholder: string, name: string) =>
    Object.prototype.hasOwnProperty.call(values, name) ? (values[name] ?? '') : placeholder,
  );
}
