import type { TFunction } from 'i18next';
import { describeSystem, platform, type SystemInfo } from '../../platform';
import { graphicsCard } from '../../viewport';
import type { FatalProblem } from '../errors/classify';
import { documentName } from '../project/project';
import type { Settings } from '../state/settings';
import { useUi } from '../state/store';
import { formatShortcut } from '../tools/shortcuts';
import { clean } from './clean';
import { recentCommands } from './recentCommands';
import { programVersion } from './version';

export interface ReportFacts {
  time: Date;
  version: string;
  runsAs: 'desktop' | 'browser';
  /** The one that ended the session, if any. */
  problem: FatalProblem | null;
  computer: SystemInfo & { graphics: string | null };
  settings: Settings;
  commands: readonly string[];
  log: readonly string[];
  /** Names of the user's files, which must not stay in the problem and in the log. */
  names: readonly string[];
}

/** Collects what the report says. Never fails: what cannot be found out is missing in it. */
export async function reportFacts(problem: FatalProblem | null): Promise<ReportFacts> {
  const { settings, project, recoverable } = useUi.getState();
  const [log, recent, computer] = await Promise.all([
    platform.readLog().catch((error: unknown) => [`(${String(error)})`]),
    platform.recentFiles.list().catch(() => []),
    describeSystem(),
  ]);
  const files = [...recent.map(({ file }) => file.name), ...recoverable.map(({ name }) => name)];
  return {
    ...{ time: new Date(), version: programVersion, problem, settings, log },
    runsAs: platform.kind === 'tauri' ? 'desktop' : 'browser',
    computer: { ...computer, graphics: graphicsCard() },
    commands: [...recentCommands()],
    // Of the open model even without a file: one from a backup has the name of the user's file.
    names: [...files, project.name].map(documentName),
  };
}

/** The whole file, readable for people. */
export function reportText(t: TFunction, facts: ReportFacts): string {
  const { computer, problem, names } = facts;
  const unknown = t('report.unknown');
  // Only these are free text. Elsewhere a file called "11" would only spoil "Windows 11".
  const cleaned = (line: string) => clean(line, names);
  const program = [
    [t('report.field.time'), localTime(facts.time)],
    [t('report.field.version'), facts.version],
    [t('report.field.runsAs'), t(`report.field.${facts.runsAs}`)],
    [
      t('report.field.problem'),
      problem ? `[${problem.kind}] ${cleaned(problem.detail)}` : t('report.none'),
    ],
  ];
  const machine = [
    [t('report.field.system'), computer.system || unknown],
    [t('report.field.webView'), computer.webView || unknown],
    [t('report.field.graphics'), computer.graphics ?? unknown],
    [t('report.field.screen'), computer.screen || unknown],
    [t('report.field.processors'), String(computer.processors ?? unknown)],
    [t('report.field.memory'), String(computer.memory ?? unknown)],
  ];
  const parts: [string, string[]][] = [
    [t('report.part.program'), program.map((field) => field.join(': '))],
    [t('report.part.computer'), machine.map((field) => field.join(': '))],
    [t('report.part.settings'), settingLines(facts.settings)],
    [t('report.part.commands'), counted(facts.commands)],
    [t('report.part.log'), facts.log.map(cleaned)],
  ];
  const text = parts
    .map(([title, lines]) => {
      const shown = lines.length > 0 ? lines : [t('report.none')];
      return [`== ${title} ==`, ...shown].join('\n');
    })
    .join('\n\n');
  return `Polyfinch · ${t('report.title')}\n\n${text}\n`;
}

/** Named one by one, so that a later setting with something personal in it does not slip in. */
function settingLines(settings: Settings): string[] {
  const { language, theme, level, navigation, snapping, snapTo, soft, softRadius } = settings;
  const { lengthUnit, shortcuts } = settings;
  const keys = Object.entries(shortcuts).flatMap(([tool, shortcut]) =>
    shortcut ? [`${tool}=${formatShortcut(shortcut, new Map(), 'en')}`] : [],
  );
  const known = {
    ...{ language, theme, level, navigation, snapping, snapTo, soft, softRadius, lengthUnit },
    shortcuts: keys.join(', ') || '-',
  };
  return Object.entries(known).map(([name, value]) => `${name}: ${String(value)}`);
}

/** `object.move ×3` instead of three equal lines. */
function counted(commands: readonly string[]): string[] {
  const runs: { name: string; count: number }[] = [];
  for (const name of commands) {
    const last = runs.at(-1);
    if (last?.name === name) last.count += 1;
    else runs.push({ name, count: 1 });
  }
  return runs.map(({ name, count }) => (count > 1 ? `${name} ×${String(count)}` : name));
}

const two = (number: number) => String(number).padStart(2, '0');

/** `2026-12-24`, as the user's calendar has it. */
export const localDay = (time: Date): string =>
  `${String(time.getFullYear())}-${two(time.getMonth() + 1)}-${two(time.getDate())}`;

const localTime = (time: Date) =>
  `${localDay(time)} ${two(time.getHours())}:${two(time.getMinutes())}`;
