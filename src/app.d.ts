// Declaración de módulos Svelte para TypeScript (sin @tsconfig/svelte implícito).
declare module '*.svelte' {
  import type { Component } from 'svelte';

  const component: Component;
  export default component;
}
