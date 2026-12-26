import { exportKinds, type ExportKind, type Level } from '../state/settings';

type PartsOf<T> = T extends `${infer Target}.${infer Format}` ? [Target, Format] : never;
/** What a file can be for. Most people know that, and not the names of formats. */
export type Target = PartsOf<ExportKind>[0];
export type ExportFormat = PartsOf<ExportKind>[1];

export const partsOf = (kind: ExportKind) => kind.split('.') as [Target, ExportFormat];

export const targets = [...new Set(exportKinds.map((kind) => partsOf(kind)[0]))];

/** Only for programs that a beginner does not have. */
const rare: readonly ExportKind[] = ['program.ply', 'program.stl'];

/** The best one first. */
export const kindsFor = (target: Target, level: Level): ExportKind[] =>
  exportKinds.filter(
    (kind) => partsOf(kind)[0] === target && (level === 'advanced' || !rare.includes(kind)),
  );

/** What the window begins with. Whoever looks whether the model can be printed is about to do so. */
export function firstKind(last: ExportKind, level: Level, isPrinting: boolean): ExportKind {
  const [target] = partsOf(last);
  const kinds = kindsFor(isPrinting ? 'print' : target, level);
  return kinds.includes(last) ? last : (kinds[0] ?? last);
}
