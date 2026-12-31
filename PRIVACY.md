# Política de Privacidad — PromptVault

Versión: **v2 (borrador)** · Última actualización: 2026-12-31

> **Nota de vigencia.** El **Modo Comunidad** descrito en la sección 2 todavía
> no está disponible: PromptVault v0.2.0 funciona únicamente en **modo local**.
> Esta versión v2 se publicará como política definitiva junto con el Modo
> Comunidad (v0.3.0). Mientras tanto, el modo local descrito en la sección 1 es
> el único activo y conserva exactamente las garantías de la política v1.

## Español

**PromptVault** es una aplicación **local-first** diseñada bajo privacidad por
defecto. Tiene dos modos claramente separados: el modo local (siempre activo
por defecto) y el Modo Comunidad (opcional, solo tras un consentimiento
explícito).

### 1. Modo local (por defecto)

1. **Sin recopilación de datos**: PromptVault no recopila, almacena ni transmite
   datos personales, prompts, estadísticas de uso ni telemetría a servidores
   externos.
2. **Almacenamiento exclusivamente local**: todos los prompts, categorías,
   etiquetas, versiones y contadores se guardan únicamente en la base de datos
   SQLite local del dispositivo del usuario.
3. **Sin cuentas ni nube**: no se requiere registro ni se sincronizan datos con
   la nube. La única conexión saliente posible es la **comprobación de
   actualizaciones** de escritorio: consulta el manifiesto público `latest.json`
   en GitHub Releases y, solo si el usuario confirma la instalación, descarga el
   instalador y su firma; no envía prompts ni datos personales. La comprobación
   automática al iniciar se puede desactivar en Ajustes.
4. **Respaldos bajo control del usuario**: en Android se desactiva la copia de
   seguridad automática en la nube (`android:allowBackup="false"`). La
   exportación e importación en formato JSON ocurre únicamente cuando el usuario
   la solicita de forma explícita.
5. **Eliminación total**: el usuario puede mover prompts a la papelera,
   eliminarlos definitivamente dentro de la aplicación o desinstalar la
   aplicación para borrar por completo los datos locales.
6. **Cifrado en reposo**: la base de datos SQLite local, sus archivos WAL y
   los respaldos automáticos previos a migraciones se guardan sin cifrado a
   nivel de aplicación en el almacenamiento privado de la app. La protección
   depende del bloqueo y del cifrado del dispositivo que ofrezca el sistema
   operativo; esta versión no incluye bóveda cifrada con contraseña ni bloqueo
   por PIN.

### 2. Modo Comunidad (opcional, próximamente en v0.3.0)

El Modo Comunidad solo se conecta cuando el usuario lo acepta de forma
explícita. Explorar el catálogo no exige cuenta; publicar, guardar y dar
estrellas, sí. Si nunca lo activa, no se envía ningún dato de la sección 1 a
PromptVault.

1. **Datos tratados**: correo electrónico, hash de contraseña (Argon2id; la
   contraseña en claro nunca se almacena), identificador de cuenta, prompts,
   categorías, etiquetas y versiones que el usuario decida sincronizar, y los
   prompts que decida publicar en el catálogo comunitario (título, cuerpo,
   etiquetas, licencia y autor visible). También qué prompts de otras personas
   guarda o marca con estrella: esas listas son privadas y de las estrellas
   solo se hace público el total.
2. **Finalidad**: prestar el servicio de cuenta, sincronización entre
   dispositivos y catálogo comunitario con moderación. No hay publicidad,
   perfilado ni venta de datos.
3. **Tokens de sesión**: los tokens de acceso y refresco se guardan en el
   almacén seguro del sistema operativo (Keychain, Credential Manager, Android
   Keystore) y nunca se exponen al WebView ni a `localStorage`.
4. **Contenido público**: lo que el usuario publica es visible para otras
   personas. Las copias publicadas son snapshots inmutables e incluyen autor y
   licencia. El usuario puede retirarlas en cualquier momento; los reportes de
   moderación pueden ocultarlas preventivamente.
5. **Cierre de sesión y desactivación**: cerrar sesión o desactivar el Modo
   Comunidad detiene la sincronización y borra los tokens del dispositivo, pero
   **no elimina los datos locales**.
6. **Derechos**: el usuario puede exportar sus datos (JSON), rectificarlos,
   eliminarlos o retirar su consentimiento desde la aplicación. La eliminación
   de la cuenta anonimiza el contenido público ya publicado y conserva
   únicamente registros mínimos de moderación e integridad.
7. **Registros**: los servidores no escriben en logs cuerpos de prompts,
   contraseñas ni tokens; solo IDs, códigos de error y métricas agregadas.
8. **Encargados y retención**: el proveedor de hosting, la base de datos
   PostgreSQL gestionada y el servicio de correo transaccional se detallarán
   antes de publicar la v0.3.0, junto con los plazos de retención concretos.
   Los datos de cuenta se conservan mientras la cuenta esté activa.

---

## English

Version: **v2 (draft)** · Last updated: 2026-12-31

> **Validity note.** The **Community Mode** described in section 2 is not
> available yet: PromptVault v0.2.0 runs in **local mode only**. This v2 policy
> will be published as final together with Community Mode (v0.3.0). Until
> then, the local mode described in section 1 is the only active mode and keeps
> every guarantee of the v1 policy.

**PromptVault** is a **local-first** application built with privacy by design.
It has two clearly separated modes: local mode (always active by default) and
Community Mode (optional, only after explicit consent).

### 1. Local mode (default)

1. **No data collection**: PromptVault does not collect, store, or transmit
   personal data, prompts, usage analytics, or telemetry to any external
   servers.
2. **Local-only storage**: all prompts, categories, tags, versions, and
   counters remain exclusively in the local SQLite database on the user's
   device.
3. **No accounts or cloud sync**: the app requires no sign-in and does not sync
   data to the cloud. The only possible outbound connection is the desktop
   **update check**: it fetches the public `latest.json` update manifest from
   GitHub Releases and, only after the user confirms installation, downloads the
   installer and its signature; it sends no prompts or personal data. Automatic
   checks on startup can be disabled in Settings.
4. **User-controlled backups**: automatic cloud backup is disabled on Android
   (`android:allowBackup="false"`). JSON export and import happen solely upon
   explicit user action.
5. **Complete deletion**: users can move prompts to trash, permanently delete
   them inside the app, or uninstall the app to remove all local data.
6. **Encryption at rest**: the local SQLite database, its WAL files, and
   automatic pre-migration backups are stored unencrypted at the application
   level in the app's private storage. Protection relies on device lock and
   any OS-level storage encryption; this version does not include a
   password-encrypted vault or PIN lock.

### 2. Community Mode (optional, coming in v0.3.0)

Community Mode only connects after the user explicitly accepts it. Browsing the
catalog needs no account; publishing, saving, and starring do. If the user
never enables it, no data from section 1 is sent to PromptVault.

1. **Data processed**: email address, password hash (Argon2id; plaintext
   passwords are never stored), account identifier, prompts, categories, tags,
   and versions the user chooses to sync, and prompts the user chooses to
   publish to the community catalog (title, body, tags, license, and visible
   author). Also which prompts by other people the user saves or stars: those
   lists are private, and only the total number of stars is public.
2. **Purpose**: providing the account, cross-device sync, and moderated
   community catalog. No advertising, profiling, or data selling.
3. **Session tokens**: access and refresh tokens are stored in the operating
   system secure storage (Keychain, Credential Manager, Android Keystore) and
   are never exposed to the WebView or `localStorage`.
4. **Public content**: whatever the user publishes is visible to others.
   Published copies are immutable snapshots including author and license. Users
   can withdraw them at any time; moderation reports may hide them preventively.
5. **Sign-out and disabling**: signing out or disabling Community Mode stops
   sync and removes tokens from the device, but **does not delete local data**.
6. **Rights**: users can export their data (JSON), rectify it, delete it, or
   withdraw consent from within the app. Account deletion anonymizes already
   published public content and keeps only minimal moderation and integrity
   records.
7. **Logs**: servers do not write prompt bodies, passwords, or tokens to logs;
   only IDs, error codes, and aggregate metrics.
8. **Processors and retention**: the hosting provider, managed PostgreSQL
   database, and transactional email service will be detailed before v0.3.0 is
   published, along with concrete retention periods. Account data is retained
   while the account is active.
