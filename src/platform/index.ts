import { isTauri } from '@tauri-apps/api/core';
import { createBrowserPlatform } from './browser';
import { createTauriPlatform } from './tauri';
import type { Platform } from './types';

export * from './types';
export { type FileErrorCode, fileErrorCodes, PlatformError } from './errors';
export { installDiagnostics } from './diagnostics';
export { describeSystem, isWebKit, isWindows, type SystemInfo } from './system';

/** Chosen when the app starts, so one build runs both in the window and in a browser. */
export const platform: Platform = isTauri() ? createTauriPlatform() : createBrowserPlatform();
