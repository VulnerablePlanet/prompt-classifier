# Política de Privacidad — PromptVault

Última actualización: 2026-12-20

## Español

**PromptVault** es una aplicación **100 % local-first** diseñada bajo privacidad por defecto:

1. **Sin recopilación de datos**: PromptVault no recopila, almacena ni transmite datos personales, prompts, estadísticas de uso ni telemetría a servidores externos.
2. **Almacenamiento exclusivamente local**: Todos los prompts, categorías, etiquetas, versiones y contadores se guardan únicamente en la base de datos SQLite local del dispositivo del usuario.
3. **Sin cuentas ni nube**: La aplicación no requiere registro, no utiliza SDKs de analítica o publicidad ni sincroniza datos con la nube. La única conexión saliente posible es la **comprobación de actualizaciones** de escritorio: consulta el manifiesto público `latest.json` en GitHub Releases y, solo si el usuario confirma la instalación, descarga el instalador y su firma; no envía prompts ni datos personales. La comprobación automática al iniciar se puede desactivar en Ajustes.
4. **Respaldos bajo control del usuario**: En Android se desactiva la copia de seguridad automática en la nube (`android:allowBackup="false"`). La exportación e importación en formato JSON ocurre únicamente cuando el usuario la solicita de forma explícita.
5. **Eliminación total**: El usuario puede mover prompts a la papelera, eliminarlos definitivamente dentro de la aplicación o desinstalar la aplicación para borrar por completo los datos locales.

---

## English

**PromptVault** is a **100% local-first** application built with privacy by design:

1. **No data collection**: PromptVault does not collect, store, or transmit personal data, prompts, usage analytics, or telemetry to any external servers.
2. **Local-only storage**: All prompts, categories, tags, versions, and counters remain exclusively in the local SQLite database on the user's device.
3. **No accounts or cloud sync**: The app requires no sign-in, includes no analytics or advertising SDKs, and does not sync data to the cloud. The only possible outbound connection is the desktop **update check**: it fetches the public `latest.json` update manifest from GitHub Releases and, only after the user confirms installation, downloads the installer and its signature; it sends no prompts or personal data. Automatic checks on startup can be disabled in Settings.
4. **User-controlled backups**: Automatic cloud backup is disabled on Android (`android:allowBackup="false"`). JSON export and import happen solely upon explicit user action.
5. **Complete deletion**: Users can move prompts to trash, permanently delete them inside the app, or uninstall the app to remove all local data.
