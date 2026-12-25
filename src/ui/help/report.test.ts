import i18next from 'i18next';
import { beforeAll, expect, it } from 'vitest';
import { initI18n } from '../i18n';
import { defaultSettings } from '../state/settings';
import { useUi } from '../state/store';
import { localDay, reportFacts, reportText, type ReportFacts } from './report';

beforeAll(() => initI18n('tr'));

const facts: ReportFacts = {
  time: new Date(2026, 11, 4, 9, 5),
  version: '1.2.3',
  runsAs: 'desktop',
  problem: null,
  computer: {
    system: 'Windows 11 (15.0.0), x86 64-bit',
    webView: 'Microsoft Edge WebView2 159.0',
    graphics: 'ANGLE (Intel)',
    processors: 8,
    memory: null,
    screen: '1920×1080, 100 %',
  },
  settings: { ...defaultSettings('tr'), shortcuts: { move: { code: 'KeyK', ctrl: true } } },
  commands: ['object.add', 'object.move', 'object.move', 'undo object.move'],
  log: [String.raw`[ERROR] No backup of C:\Users\Ayşe\Masa.polyfinch: denied`, 'Masa closed'],
  names: ['Masa'],
};

it('is readable and holds everything that helps', () => {
  const text = reportText(i18next.t, facts);
  for (const line of [
    'Hazırlandığı an: 2026-12-04 09:05',
    'Sürüm: 1.2.3',
    'Çalıştığı yer: masaüstü programı',
    'Sorun: yok',
    'Ekran kartı: ANGLE (Intel)',
    'Bellek (GB, yaklaşık): bilinmiyor',
    'level: basic',
    'shortcuts: move=Ctrl + K',
    'object.move ×2\nundo object.move',
    '[ERROR] No backup of <path>: denied\n<name> closed',
  ]) {
    expect(text).toContain(`${line}\n`);
  }
});

it('gives no names away, not in the problem either', () => {
  const detail = String.raw`Error: C:\Users\Ayşe\Masa.polyfinch` + '\n← RuntimeError: unreachable';
  const text = reportText(i18next.t, { ...facts, problem: { kind: 'crash', detail } });
  expect(text).toContain('Sorun: [crash] Error: <path>\n← RuntimeError: unreachable\n');
  expect(text).not.toMatch(/Ayşe|Masa/);
});

it('looks for the names of files only where they can be', () => {
  const log = ['closed 11', 'move closed'];
  const text = reportText(i18next.t, { ...facts, names: ['11', 'move', 'basic', '1'], log });
  for (const line of [
    'Sistem: Windows 11 (15.0.0), x86 64-bit',
    'level: basic',
    'shortcuts: move=Ctrl + K',
    'object.move ×2\nundo object.move',
    'closed <name>\n<name> closed',
  ]) {
    expect(text).toContain(`${line}\n`);
  }
});

it('knows the name of a model that has no file, such as one from a backup', async () => {
  const before = useUi.getState().project;
  useUi.setState({ project: { name: 'Ayşe odası', file: null, modified: true } });
  expect((await reportFacts(null)).names).toContain('Ayşe odası');
  useUi.setState({ project: before });
});

it('says so when there is nothing to tell', () => {
  const text = reportText(i18next.t, { ...facts, commands: [], log: [] });
  expect(text).toContain('== Son komutlar (eskiden yeniye) ==\nyok\n');
  expect(text.endsWith('== Günlüğün son satırları ==\nyok\n')).toBe(true);
});

it('has the date of the calendar on the wall, not of Greenwich', () => {
  expect(localDay(new Date(2026, 0, 2, 0, 30))).toBe('2026-01-02');
});
