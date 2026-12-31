/**
 * Reglas de presentación compartidas por los dos formularios de prompt (alta y
 * edición): análisis de etiquetas y campo al que pertenece cada error.
 */
import type { AppError } from '$lib/api/bindings';

export const MAX_TAGS_PER_PROMPT = 32;

/** Convierte el texto separado por comas en la lista de etiquetas. */
export function parseTags(text: string): string[] {
  return text
    .split(',')
    .map((tag) => tag.trim())
    .filter((tag) => tag.length > 0);
}

export type PromptField = 'title' | 'body' | 'tags' | 'category';

/**
 * Campo del formulario al que corresponde un error del núcleo, o `null` si no
 * es de ningún campo y debe ir a un aviso general.
 *
 * El prefijo del código manda sobre `field`: los errores de nombre de etiqueta
 * llegan con `field: "name"`, que no existe en estos formularios.
 */
export function promptFieldForError(error: Pick<AppError, 'code' | 'field'>): PromptField | null {
  if (error.code.startsWith('tag.')) return 'tags';
  if (error.code.startsWith('category.')) return 'category';
  if (error.field === 'title' || error.field === 'body' || error.field === 'tags') {
    return error.field;
  }
  return null;
}
