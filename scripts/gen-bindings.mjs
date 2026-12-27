/**
 * Genera `src/lib/api/bindings.ts` exportando los tipos IPC de Rust.
 *
 * Existe para evitar el prefijo POSIX `VAR=1 cargo ...` del script npm, que
 * falla en cmd.exe/PowerShell de Windows. Aquí se inyecta la variable de
 * entorno de forma portable con Node y se ejecuta Cargo en `src-tauri/`.
 *
 * Argumentos:
 * - `--out <ruta>`: escribe los bindings en otra ruta relativa a la raíz.
 *   Se usa para verificar el modo Comunidad sin pisar los bindings de defecto.
 * - Cualquier otro argumento se reenvía a Cargo (p. ej. `--features community`).
 */
import { spawnSync } from 'node:child_process';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(fileURLToPath(new URL('.', import.meta.url)), '..');
const extraArgs = [];
let outPath = null;
const argv = process.argv.slice(2);
for (let index = 0; index < argv.length; index += 1) {
  const arg = argv[index];
  if (arg === '--out') {
    outPath = argv[index + 1] ?? null;
    index += 1;
  } else {
    extraArgs.push(arg);
  }
}

const env = { ...process.env, PROMPTVAULT_EXPORT_BINDINGS: '1' };
if (outPath) {
  env.PROMPTVAULT_BINDINGS_PATH = resolve(root, outPath);
}

const result = spawnSync('cargo', ['run', '--quiet', ...extraArgs], {
  cwd: resolve(root, 'src-tauri'),
  env,
  stdio: 'inherit',
});

if (result.error) {
  console.error(`No se pudo ejecutar cargo: ${result.error.message}`);
  process.exit(1);
}

process.exit(result.status ?? 1);
