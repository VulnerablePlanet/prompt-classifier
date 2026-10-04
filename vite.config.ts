import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { fileURLToPath, URL } from 'node:url';

// Tauri exige puerto fijo en dev y un dist predecible en build.
export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,

  // Alias `$lib` para toda la app (D-18: el cliente IPC es la unica salida).
  resolve: {
    alias: { $lib: fileURLToPath(new URL('./src/lib', import.meta.url)) },
  },

  server: {
    port: 1420,
    strictPort: true,
    host: process.env['TAURI_DEV_HOST'] ?? 'localhost',
    hmr: process.env['TAURI_DEV_HOST']
      ? { protocol: 'ws', host: process.env['TAURI_DEV_HOST'], port: 1421 }
      : undefined,
    watch: { ignored: ['**/src-tauri/**'] },
  },

  // Variables de entorno de Tauri también disponibles en el frontend.
  envPrefix: ['VITE_', 'TAURI_ENV_*'],

  build: {
    target: 'es2022',
    sourcemap: !!process.env['TAURI_ENV_DEBUG'],
  },
});
