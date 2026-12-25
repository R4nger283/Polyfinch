import type { Change, CoreSession } from '../../session';

const MOST = 40;
/** Lives beside the interface, because a crash takes the interface and the core away. */
const recent: string[] = [];

/** Names only: the parameters would tell what the model looks like. */
export function commandLine({ kind, command }: Pick<Change, 'kind' | 'command'>): string | null {
  switch (kind) {
    case 'preview':
    case 'cancel':
      return null;
    case 'execute':
    case 'commit':
      return command?.name ?? null;
    case 'reset':
      return 'reset';
    default:
      return command ? `${kind} ${command.name}` : kind;
  }
}

export function rememberCommands(session: Pick<CoreSession, 'subscribe'>): void {
  session.subscribe((change) => {
    const line = commandLine(change);
    if (line) recent.push(line);
    if (recent.length > MOST) recent.shift();
  });
}

/** Oldest first. */
export const recentCommands = (): readonly string[] => recent;
