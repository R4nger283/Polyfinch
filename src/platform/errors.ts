/**
 * What can go wrong with a file. The text for the user is the i18n key `error.<code>`.
 * The names are a contract with `src-tauri/src/error.rs`.
 */
export const fileErrorCodes = [
  'file.notFound',
  'file.folderMissing',
  'file.unreachable',
  'file.noPermission',
  'file.inUse',
  'file.diskFull',
  'file.pathTooLong',
  'file.tooLarge',
  'file.notAFile',
  'file.notAllowed',
  'file.dialogOpen',
  'file.failed',
] as const;

export type FileErrorCode = (typeof fileErrorCodes)[number];

export class PlatformError extends Error {
  override readonly name = 'PlatformError';
  readonly code: FileErrorCode;

  /** `detail` is English and for the log; the user sees the text behind the code. */
  constructor(code: FileErrorCode, detail: string) {
    super(detail);
    this.code = code;
  }
}

/** Gives every failure a code, whatever was thrown. */
export function toPlatformError(error: unknown): PlatformError {
  if (error instanceof PlatformError) return error;
  if (typeof error === 'object' && error !== null && 'code' in error) {
    const code = fileErrorCodes.find((known) => known === error.code);
    if (code) return new PlatformError(code, 'detail' in error ? String(error.detail) : code);
  }
  return new PlatformError('file.failed', String(error));
}
