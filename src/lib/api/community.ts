/**
 * Cliente IPC del Modo Comunidad (D-18). Solo lo carga la build con el modo
 * activo. Toda la red y los tokens viven en Rust: aquí nunca llega ninguno.
 */
import {
  commands,
  type CommunityCollectionQuery,
  type CommunityListQuery,
  type LoginInput,
  type PublishLocalPromptInput,
  type RegisterInput,
  type ReportCommunityPromptInput,
  type ResetPasswordInput,
  type SetCommunityMarkInput,
} from './bindings.community';
import { unwrap } from './client';

export type * from './bindings.community';

export const communityApi = {
  account: {
    /** Hay sesión guardada en el dispositivo (no consulta la red). */
    status: () => unwrap(commands.communitySessionStatus()),
    me: () => unwrap(commands.communityMe()),
    login: (input: LoginInput) => unwrap(commands.communityLogin(input)),
    register: (input: RegisterInput) => unwrap(commands.communityRegister(input)),
    verifyEmail: (token: string) => unwrap(commands.communityVerifyEmail({ token })),
    forgotPassword: (email: string) => unwrap(commands.communityForgotPassword({ email })),
    resetPassword: (input: ResetPasswordInput) => unwrap(commands.communityResetPassword(input)),
    logout: () => unwrap(commands.communityLogout()),
    logoutEverywhere: () => unwrap(commands.communityRevokeAllSessions()),
    export: () => unwrap(commands.communityExportAccount()),
    delete: () => unwrap(commands.communityDeleteAccount()),
  },

  prompt: {
    list: (query: CommunityListQuery) => unwrap(commands.communityListPrompts(query)),
    get: (id: string) => unwrap(commands.communityGetPrompt(id)),
    collection: (query: CommunityCollectionQuery) =>
      unwrap(commands.communityListCollection(query)),
    setMark: (input: SetCommunityMarkInput) => unwrap(commands.communitySetMark(input)),
    /** Rust lee el prompt de la biblioteca: la UI solo indica cuál. */
    publish: (input: PublishLocalPromptInput) => unwrap(commands.communityPublishLocal(input)),
    withdraw: (id: string) => unwrap(commands.communityDeletePrompt(id)),
    import: (id: string) => unwrap(commands.communityImportPrompt(id)),
    recordCopy: (id: string) =>
      unwrap(commands.communityCopyPrompt({ id, clientEventId: crypto.randomUUID() })),
    report: (input: ReportCommunityPromptInput) => unwrap(commands.communityReportPrompt(input)),
  },
} as const;
