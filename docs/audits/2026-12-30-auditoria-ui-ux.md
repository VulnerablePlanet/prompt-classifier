# Auditoría y modernización de UI/UX (2026-12-30)

Alcance: frontend (`src/`). No se tocaron el núcleo Rust, el contrato IPC, el
servidor ni las dependencias. Se conservan paleta, tipografía, shell y documento
único de [ADR-038](../decisions/adr-038.md).

## Método

La app compilada se recorrió en Chromium con un IPC de Tauri simulado: 1280, 800,
390 y 320 px, en claro y oscuro. Cada hallazgo marcado «reproducido» falló en una
comprobación automatizada antes del cambio y pasa después. El arnés no se versiona.

## Hallazgos

| Sev.    | Hallazgo (reproducido)                                                              | Causa raíz                                             | Solución                                       |
| ------- | ----------------------------------------------------------------------------------- | ------------------------------------------------------ | ---------------------------------------------- |
| Crítico | «Eliminar definitivamente» borraba al primer clic                                   | Acción conectada directamente al IPC                   | `ConfirmDialog` con foco en la salida segura   |
| Crítico | Escape, cerrar o «atrás» perdían una edición                                        | Solo se protegía el borrador del editor                | `onDirtyChange` y confirmación en `App`        |
| Alto    | Tab salía del modal, el foco se perdía al cerrar, el fondo se desplazaba            | Cada diálogo gestionaba el foco por su cuenta          | Acción única `use:modal` e `inert` en el shell |
| Alto    | Con texto y filtro, el filtro parecía activo pero no se aplicaba                    | `prompt_search` no admite filtros                      | Aviso en la UI; el contrato no cambia          |
| Alto    | Copiar o marcar favorito reducía la lista de 100 a 50 y la hacía parpadear          | Las acciones reutilizaban `search.run()`               | `search.refresh()`                             |
| Alto    | Un nombre de etiqueta inválido al editar no mostraba ningún error                   | El núcleo envía `field: "name"`, que la UI no esperaba | `promptFieldForError` compartido               |
| Alto    | Fallo de categorías invisible; fallo de listado sin reintento                       | `taxonomy.errorCode` no se leía                        | Aviso y «Reintentar»                           |
| Medio   | Títulos tapados por la cabecera (64 px) y foco oculto tras las barras               | Faltaba `scroll-padding`                               | Definido en `app.css`                          |
| Medio   | Navegación activa fija al desplazarse; `prefers-reduced-motion` ignorado            | Estado solo por clic; `behavior: 'smooth'` en JS       | `dom/scroll.ts`                                |
| Medio   | Objetivos táctiles de 18 a 40 px                                                    | `--control-height-sm` igual en ratón y táctil          | El token sube a 44 px con `pointer: coarse`    |
| Medio   | Desbordamiento horizontal de 13 px a 320 px                                         | Columnas de grid con mínimo intrínseco                 | `minmax(0, 1fr)`                               |
| Medio   | Diff LCS de todas las versiones al abrir el detalle                                 | `{@const}` evaluado con la versión plegada             | Cálculo al desplegar                           |
| Medio   | Formulario de categoría lejos de su botón, bajo «Guardar»                           | HTML no permite formularios anidados                   | Campos junto al selector, con atributo `form`  |
| Medio   | «Aún no hay prompts» antes de la primera respuesta                                  | `idle` significaba «sin cargar» y «cargado»            | `search.loaded`                                |
| Bajo    | Recientes eliminados, elipsis rota, nombre accesible distinto del visible           | Varias                                                 | Corregido en cada componente                   |
| Bajo    | Estrella e insignia duplicadas, iconos de texto, márgenes y CSS de diálogo repetido | Copia entre componentes                                | Consolidado en `app.css`                       |

## Criterios de consistencia

- **Rojo sólido** (`btn-danger`) solo para pérdida de datos; una acción delicada
  pero reversible usa `btn-danger-quiet`.
- **Diálogos**: `.modal-backdrop` + `.modal-dialog` + `use:modal`. El ancho se fija
  con `--modal-width`. Ningún componente escucha Escape por su cuenta.
- **Errores**: en su campo, con `aria-describedby` y foco; si no pertenecen a un
  campo, en un aviso.
- **Tras una acción** sobre un prompt se usa `search.refresh()`; `run()` queda para
  criterios nuevos.
- **Tamaños compactos** siempre con `--control-height-sm`, para heredar los 44 px.

## Verificación

| Comprobación                                 | Antes                  | Después                            |
| -------------------------------------------- | ---------------------- | ---------------------------------- |
| `pnpm check`, `pnpm run lint:fe`             | sin errores            | sin errores                        |
| `pnpm run test:fe`                           | 110 pasan              | 131 pasan                          |
| Comprobaciones de comportamiento en Chromium | 0 de 20                | 20 de 20                           |
| axe-core (WCAG 2.2 AA + buenas prácticas)    | 1 a 3 reglas por vista | 0 en las vistas y estados probados |
| Abrir detalle, 30 versiones × 600 líneas     | 120 ms (mediana de 7)  | 41 ms (mediana de 7)               |
| JavaScript / CSS (gzip)                      | 44,4 / 5,9 kB          | 47,8 / 6,1 kB                      |

El JavaScript crece 3,4 kB (gzip) por los diálogos, avisos y estados nuevos.

**No verificado**: la app empaquetada con Tauri, WebKitGTK/WKWebView, un dispositivo
Android físico y lectores de pantalla reales. No se ejecutaron los tests de Rust
porque no hay cambios en ese código.

## Limitaciones y próximos pasos

| Prioridad | Mejora                                                                          | Esfuerzo |
| --------- | ------------------------------------------------------------------------------- | -------- |
| Alta      | Añadir filtros a `prompt_search` (Rust + bindings) y retirar el aviso de la UI  | Medio    |
| Alta      | Probar con NVDA/VoiceOver/TalkBack y en un Android físico                       | Bajo     |
| Media     | Versionar una suite E2E de Playwright con axe en CI                             | Medio    |
| Media     | Vistas separadas: con muchos resultados, el editor queda al final del documento | Alto     |
| Baja      | Plurales del resumen de importación («1 categorías nuevas»)                     | Bajo     |
| Baja      | Retirar claves i18n e iconos sin uso                                            | Bajo     |
