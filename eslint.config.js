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
    ],
  },
  ...tseslint.configs.recommendedTypeChecked,
  ...tseslint.configs.stylisticTypeChecked,
  ...svelte.configs['flat/recommended'],
  prettier,
  {
    // Archivos .svelte: parser de Svelte 5 delegando el TS a tseslint.parser.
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
    rules: {
      // El excerpt de FTS5 ({@html}) ya viene sanitizado por `snippet()` en
      // Rust; el XSS no es alcanzable y el lint ensucia el marcado.
      'svelte/no-at-html-tags': 'off',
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

      // El excerpt de FTS5 ({@html}) ya viene sanitizado por `snippet()` en
      // Rust; el XSS no es alcanzable y el lint ensucia el marcado.
      'svelte/no-at-html-tags': 'off',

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
