import tseslint from 'typescript-eslint';
import svelte from 'eslint-plugin-svelte';
import prettier from 'eslint-config-prettier';
import globals from 'globals';
import svelteParser from 'svelte-eslint-parser';

export default tseslint.config(
  {
    ignores: [
      'build/**',
      'dist/**',
      'src-tauri/**',
      'src/lib/api/bindings.ts', // GENERADO por tauri-specta: no se edita a mano
      'src/lib/api/bindings.community.ts', // GENERADO por `gen:bindings:community`; no se versiona
      // Scripts de build en Node puro (fuera del tsconfig de la app); Prettier sí los verifica.
      'scripts/**',
    ],
  },
  ...tseslint.configs.recommendedTypeChecked,
  ...tseslint.configs.stylisticTypeChecked,
  ...svelte.configs['flat/recommended'],
  prettier,
  {
    // Archivos .svelte: parser de Svelte 5 delegando el TS a tseslint.parser.
    //
    // `svelte/no-at-html-tags` queda ACTIVO a propósito (viene de
    // `flat/recommended`). El excerpt de búsqueda viaja como segmentos planos
    // (`text` + `matched`) y Svelte escapa el texto al renderizar, así que no
    // hay ningún motivo legítimo para inyectar HTML en la UI.
    files: ['**/*.svelte'],
    languageOptions: {
      parser: svelteParser,
      parserOptions: {
        parser: tseslint.parser,
        projectService: true,
        extraFileExtensions: ['.svelte'],
      },
      globals: { ...globals.browser },
    },
  },
  {
    // Configuración de build: `process.env['VAR']` es intencional para vars
    // opcionales (dot-notation rompería la verificacion de tipos).
    files: ['vite.config.ts'],
    rules: { '@typescript-eslint/dot-notation': 'off' },
  },
  {
    // Stores con runes viven en .svelte.ts: sintaxis `$state` de Svelte 5.
    files: ['**/*.svelte.ts'],
    languageOptions: {
      parser: svelteParser,
      parserOptions: {
        parser: tseslint.parser,
        projectService: true,
      },
      globals: { ...globals.browser },
    },
  },
  {
    // TypeScript plano (stores runes incluidos: son TS con $state).
    files: ['**/*.ts', '**/*.js'],
    languageOptions: {
      parserOptions: {
        projectService: {
          allowDefaultProject: ['svelte.config.js', 'eslint.config.js'],
        },
      },
      globals: { ...globals.browser, ...globals.node },
    },
    rules: {
      '@typescript-eslint/no-unused-vars': ['error', { argsIgnorePattern: '^_' }],
      '@typescript-eslint/consistent-type-imports': 'error',
      '@typescript-eslint/no-floating-promises': 'error', // promesas huérfanas = bug
      '@typescript-eslint/no-misused-promises': 'error',

      // D-18: invoke() solo puede salir por src/lib/api/client.ts
      'no-restricted-imports': [
        'error',
        {
          patterns: [
            {
              group: ['@tauri-apps/api/core', '@tauri-apps/api'],
              allowTypeImports: true,
              message: 'invoke() va exclusivamente por src/lib/api/client.ts (D-18)',
            },
          ],
        },
      ],
    },
  },
);
