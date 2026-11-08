import { defineConfig } from 'vitest/config';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { svelteTesting } from '@testing-library/svelte/vite';
import { fileURLToPath, URL } from 'node:url';

// Tauri exige puerto fijo en dev y un dist predecible en build.
export default defineConfig({
  // `svelteTesting` solo actúa bajo Vitest: resuelve el Svelte de navegador
  // (no el de SSR) y limpia el DOM entre tests de componentes.
  plugins: [svelte(), svelteTesting()],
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

  // Tests del frontend (D-19/validación). `environment: node` por defecto: la
  // lógica pura (i18n, cliente IPC, stores) no necesita DOM. Los tests de
  // componentes piden jsdom con `// @vitest-environment jsdom` en el archivo.
  test: {
    environment: 'node',
    include: ['src/**/*.{test,spec}.ts'],
  },
});
