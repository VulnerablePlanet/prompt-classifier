// Svelte 5: montaje explícito con la API `mount` (reemplaza el bootstrap automático).
import { mount } from 'svelte';
import App from './App.svelte';
import { initLocale } from '$lib/i18n';
import { initTheme } from '$lib/stores/theme.svelte';
import './app.css';

// Antes de montar: la primera pintura ya sale en el idioma y el tema elegidos.
initLocale();
initTheme();

const app = mount(App, {
  target: document.getElementById('app')!,
});

export default app;
