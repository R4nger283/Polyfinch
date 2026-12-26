/** What the panel says about each thing that can be wrong with a print. */
import type { Command, PrintFinding, PrintFlaw, PrintReport } from '../../session';

/** `unknown`: something else has to be put right before anybody can tell. */
export type RowState = 'fine' | 'problem' | 'warning' | 'unknown';

export interface PrintRow {
  flaw: PrintFlaw;
  state: RowState;
  finding: PrintFinding | null;
}

/** In the order in which it is best put right. */
const flaws: readonly PrintFlaw[] = ['tooLarge', 'open', 'turned', 'crossing', 'thin', 'hanging'];

export const rowsOf = ({ findings, unmeasured }: PrintReport): PrintRow[] =>
  flaws.map((flaw) => {
    const finding = findings.find((it) => it.flaw === flaw) ?? null;
    if (finding) return { flaw, finding, state: finding.isSerious ? 'problem' : 'warning' };
    // Of what is open nobody can say how thick it is or what is below it.
    const isUnknown = unmeasured.length > 0 && (flaw === 'thin' || flaw === 'hanging');
    return { flaw, finding, state: isUnknown ? 'unknown' : 'fine' };
  });

export type Verdict = 'ready' | 'look' | 'notYet';

export function verdictOf(rows: readonly PrintRow[]): Verdict {
  const has = (state: RowState) => rows.some((row) => row.state === state);
  if (has('problem') || has('unknown')) return 'notYet';
  return has('warning') ? 'look' : 'ready';
}

export type RepairName = 'shrink' | 'thicken' | 'closeHoles' | 'fixFacing' | 'joinPieces';

/** What the button for a command from the report says. */
export function repairName(command: Command): RepairName | null {
  switch (command.name) {
    case 'object.resizeWhole':
      return 'shrink';
    case 'modifier.add':
      return 'thicken';
    case 'object.repair':
      return command.params.repair;
    default:
      return null;
  }
}

/** Two digits, never more than it is: 0.996 mm is less than the 1 mm that somebody asked for. */
export function roughly(metres: number): number {
  if (!(metres > 0)) return 0;
  const digit = Math.floor(Math.log10(metres)) - 1;
  // The core stores 32-bit floats: 0.4 mm may arrive as 0.39999 mm.
  return Number(`${String(Math.floor(metres / 10 ** digit + 1e-3))}e${String(digit)}`);
}
