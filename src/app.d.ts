// Declaración de módulos Svelte para TypeScript (sin @tsconfig/svelte implícito).
declare module '*.svelte' {
  import type { Component } from 'svelte';

  const component: Component;
  export default component;
}

// Variables que inyecta el CLI de Tauri al compilar el frontend (Vite).
interface ImportMetaEnv {
  readonly TAURI_ENV_PLATFORM?: string;
}
