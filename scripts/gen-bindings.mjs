/**
 * Genera `src/lib/api/bindings.ts` exportando los tipos IPC de Rust.
 *
 * Existe para evitar el prefijo POSIX `VAR=1 cargo ...` del script npm, que
 * falla en cmd.exe/PowerShell de Windows. Aquí se inyecta la variable de
 * entorno de forma portable con Node y se ejecuta Cargo en `src-tauri/`.
 */
import { spawnSync } from 'node:child_process';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(fileURLToPath(new URL('.', import.meta.url)), '..');
const result = spawnSync('cargo', ['run', '--quiet'], {
  cwd: resolve(root, 'src-tauri'),
  env: { ...process.env, PROMPTVAULT_EXPORT_BINDINGS: '1' },
  stdio: 'inherit',
});

if (result.error) {
  console.error(`No se pudo ejecutar cargo: ${result.error.message}`);
  process.exit(1);
}

process.exit(result.status ?? 1);
