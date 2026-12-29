/**
 * Finds what is wrong with a lesson before anybody takes it. Its sentences are for the people who
 * write the lessons, in Turkish. Node can run this file directly: see `checks/index.ts`.
 */
import { checks, operators } from './checks/index.ts';
import { startNames } from './names.ts';

/** What the program has. A list that is missing is not checked. */
export interface Known {
  commands?: ReadonlySet<string>;
  /** Values of `data-tutorial-id`. */
  targets?: (id: string) => boolean;
  /** Names on the screen, by language: what stands between `**` must be one of them. */
  names?: Record<'tr' | 'en', ReadonlySet<string>>;
  /** Files beside `lesson.json`. */
  files?: ReadonlySet<string>;
  /** It comes fresh from the recorder: its texts are still to be written. */
  isDraft?: boolean;
}

/** With this the recorder begins every text that the author still has to write. */
export const unwritten = { tr: 'YAZILACAK:', en: 'TO WRITE:' };

type Data = Record<string, unknown>;
type Report = (where: string, problem: string) => void;

const languages = ['tr', 'en'] as const;
const last = 'last';
const faceSides = ['top', 'bottom', 'front', 'back', 'left', 'right'];
const uiActions: Record<string, readonly string[]> = {
  'camera.turn': ['yaw', 'pitch'],
  'camera.zoom': ['times'],
  'camera.slide': ['share'],
  'camera.side': ['side'],
  'camera.showAll': [],
  'history.undo': [],
  'print.check': [],
  'view.materials': [],
};
export const uiActionNames = Object.keys(uiActions);

const isData = (value: unknown): value is Data =>
  typeof value === 'object' && value !== null && !Array.isArray(value);
const isText = (value: unknown): value is string => typeof value === 'string' && value !== '';
const isNumber = (value: unknown): value is number => Number.isFinite(value);
const isVector = (value: unknown, ...lengths: number[]) =>
  Array.isArray(value) && lengths.includes(value.length) && value.every(isNumber);
const listOf = (value: unknown): unknown[] => (Array.isArray(value) ? value : []);

/** More of them are no longer seen at one glance. */
const MOST_PARTS = 6;

/** Texts are short on purpose: one look, then the hands go on. */
const MOST_SENTENCES = 2;
export const sentencesIn = (text: string): number =>
  text
    // A name from the screen may have a question mark of its own.
    .replaceAll(/\*\*(.+?)\*\*/g, (_, name: string) => name.replaceAll(/[.!?…]/g, ''))
    .split(/[.!?…]+(?=\s|$)/)
    .filter((part) => /\p{L}/u.test(part)).length;

/** Every sentence begins with the place, e.g. `adım 3 (ayak-ekle) · complete.where`. */
export function lessonProblems(lesson: unknown, known: Known): string[] {
  const problems: string[] = [];
  const report: Report = (where, problem) => problems.push(`${where}: ${problem}`);
  if (!isData(lesson)) return ['en dışta { } bekleniyor'];

  onlyKeys(lesson, 'ders', report, [
    ...['$schema', 'id', 'version', 'kind', 'title', 'summary', 'minutes', 'level', 'requires'],
    ...['startScene', 'forPrinting', 'steps'],
  ]);
  if (!isText(lesson.id)) report('id', 'metin bekleniyor');
  if (!Number.isInteger(lesson.version) || Number(lesson.version) < 1) {
    report('version', '1 ya da daha büyük bir tam sayı bekleniyor');
  }
  oneOf(lesson.kind, ['guided', 'challenge', 'tip'], 'kind', report);
  oneOf(lesson.level, ['basic', 'advanced'], 'level', report);
  if (!isNumber(lesson.minutes) || lesson.minutes <= 0) report('minutes', 'süre bekleniyor');
  if (!Array.isArray(lesson.requires) || !lesson.requires.every(isText)) {
    report('requires', 'ders kimliklerinin listesi bekleniyor (boş olabilir)');
  }
  checkText(lesson.title, 'title', known, report);
  checkText(lesson.summary, 'summary', known, report);
  if (lesson.startScene !== undefined) {
    if (!isText(lesson.startScene)) report('startScene', 'dosya adı bekleniyor');
    else if (known.files && !known.files.has(lesson.startScene)) {
      report('startScene', `${lesson.startScene} ders klasöründe yok`);
    }
  }

  if (lesson.forPrinting !== undefined) {
    if (lesson.forPrinting !== true)
      report('forPrinting', 'yalnızca true olur; gerekmiyorsa yazılmaz');
    if (lesson.startScene !== undefined) report('forPrinting', 'startScene ile birlikte olmaz');
  }

  const steps = listOf(lesson.steps);
  if (steps.length === 0) report('steps', 'en az bir adım bekleniyor');
  if (lesson.kind === 'guided' && (steps.length < 5 || steps.length > 12)) {
    report('steps', `rehberli derste 5–12 adım olur, burada ${String(steps.length)} var`);
  }
  const isChallenge = lesson.kind === 'challenge';
  if (isChallenge && steps.length > MOST_PARTS) {
    report('steps', `alıştırmada en çok ${String(MOST_PARTS)} madde olur`);
  }
  const ids = new Set<unknown>();
  /** Grows from step to step: a name can only be used after the step that gives it. */
  const there = lesson.startScene === undefined ? startNames.slice(0, 1) : startNames;
  const aliases = new Set(there.map((name) => `@${name}`));
  steps.forEach((step, index) => {
    const id = isData(step) && isText(step.id) ? step.id : '?';
    const place = `adım ${String(index + 1)} (${id})`;
    if (!isData(step)) {
      report(place, '{ } bekleniyor');
      return;
    }
    if (id === '?') report(place, 'id eksik');
    else if (ids.has(id)) report(place, 'bu id başka bir adımda da var');
    ids.add(id);
    const inStep: Report = (where, problem) => {
      report(`${place} · ${where}`, problem);
    };
    checkStep(step, aliases, known, inStep);
    if (isChallenge) {
      checkPart(step, inStep);
      // "Do it for me" does all parts one after another.
      aliases.add(`@${last}`);
    }
  });
  return problems;
}

function checkStep(step: Data, aliases: Set<string>, known: Known, report: Report) {
  onlyKeys(step, 'adım', report, [
    ...['id', 'text', 'hint', 'highlight', 'viewport', 'complete', 'auto'],
  ]);
  checkText(step.text, 'text', known, report);
  if (step.hint !== undefined) checkText(step.hint, 'hint', known, report);

  if (step.highlight !== undefined && !Array.isArray(step.highlight)) {
    report('highlight', 'liste bekleniyor');
  }
  for (const id of listOf(step.highlight)) {
    if (!isText(id)) {
      report('highlight', 'metin bekleniyor');
      continue;
    }
    const at = id.indexOf('@');
    if (at >= 0) checkRef(id.slice(at), aliases, 'highlight', report);
    if (known.targets && !known.targets(id)) report('highlight', `${id} arayüzde yok`);
  }
  if (step.viewport !== undefined) checkHints(step.viewport, aliases, report);

  const bound = new Set<string>();
  checkCondition(step.complete, 'complete', aliases, bound, known, report);
  const isRead = isData(step.complete) && step.complete.type === 'manual';
  if (step.auto === undefined) {
    if (!isRead) report('auto', 'doğrulamalı adımda "Benim için yap" karşılığı bulunmalı');
  } else if (isRead) report('auto', 'yalnızca okunan (manual) adımda olmaz');
  else checkAuto(step.auto, aliases, known, report);
  for (const alias of bound) aliases.add(alias);
}

/** A part of the goal of a challenge: the user is on their own, and only the scene counts. */
function checkPart(step: Data, report: Report) {
  for (const field of ['highlight', 'viewport']) {
    if (step[field] !== undefined) report(field, 'alıştırmada yer gösterilmez');
  }
  if (step.hint === undefined) report('hint', 'alıştırmada her maddenin ipucu bulunmalı');
  const isScene = (condition: unknown): boolean => {
    if (!isData(condition)) return true;
    if (condition.type === 'all' || condition.type === 'any') {
      return listOf(condition.of).every(isScene);
    }
    return !['manual', 'command', 'ui'].includes(String(condition.type));
  };
  if (!isScene(step.complete)) {
    report('complete', 'alıştırma yalnızca sahneye bakar: scene, some, all, any');
  }
}

function checkCondition(
  condition: unknown,
  where: string,
  aliases: ReadonlySet<string>,
  bound: Set<string>,
  known: Known,
  report: Report,
) {
  if (!isData(condition)) {
    report(where, '{ "type": … } bekleniyor');
    return;
  }
  switch (condition.type) {
    case 'manual':
      onlyKeys(condition, where, report, ['type']);
      if (where !== 'complete') report(where, 'manual başka koşullarla birleşmez');
      return;
    case 'all':
    case 'any': {
      onlyKeys(condition, where, report, ['type', 'of']);
      const parts = listOf(condition.of);
      if (parts.length < 2) report(where, `${condition.type} en az iki koşul ister (of)`);
      parts.forEach((part, index) => {
        checkCondition(part, `${where}.of[${String(index)}]`, aliases, bound, known, report);
      });
      return;
    }
    case 'command': {
      onlyKeys(condition, where, report, ['type', 'name', 'where', 'bind']);
      checkCommandName(condition.name, where, known, report);
      if (condition.where !== undefined) checkWhere(condition.where, null, where, report);
      for (const test of Object.values(isData(condition.where) ? condition.where : {})) {
        for (const ref of refsIn(test)) checkRef(ref, aliases, where, report);
      }
      if (condition.bind === undefined) return;
      const own = checkName(condition.bind, `${where}.bind`, aliases, report);
      own?.forEach((alias) => bound.add(alias));
      return;
    }
    case 'some': {
      onlyKeys(condition, where, report, ['type', 'as', 'of']);
      const own = checkName(condition.as, `${where}.as`, aliases, report);
      const parts = listOf(condition.of);
      if (parts.length === 0) report(where, 'some en az bir koşul ister (of)');
      const inside = new Set([...aliases, ...(own ?? [])]);
      parts.forEach((part, index) => {
        const at = `${where}.of[${String(index)}]`;
        if (isData(part) && part.type !== 'scene') report(at, 'some içinde yalnızca scene olur');
        else checkCondition(part, at, inside, bound, known, report);
      });
      return;
    }
    case 'scene':
    case 'ui': {
      const allowed = ['type', 'check', 'where'];
      if (condition.type === 'scene') allowed.push('target', 'other');
      onlyKeys(condition, where, report, allowed);
      const { check: name } = condition;
      const check = isText(name) ? checks[condition.type][name] : undefined;
      if (!check) {
        report(where, `${String(name)} diye bir ${condition.type} denetimi yok`);
        return;
      }
      checkWhere(condition.where, check.fields, where, report);
      const needed = { nothing: 0, target: 1, targetAndOther: 2 }[check.needs];
      (['target', 'other'] as const).forEach((key, index) => {
        if (index < needed) checkRef(condition[key], aliases, `${where}.${key}`, report);
        else if (condition[key] !== undefined) report(`${where}.${key}`, 'bu denetim kullanmaz');
      });
      return;
    }
    default:
      report(where, `${String(condition.type)} diye bir koşul türü yok`);
  }
}

/** A name that a lesson gives; as a list of one alias, or null when it cannot be used. */
function checkName(
  name: unknown,
  where: string,
  aliases: ReadonlySet<string>,
  report: Report,
): [string] | null {
  if (!isText(name) || !/^[a-z][a-z0-9-]*$/.test(name)) {
    report(where, 'küçük harf, rakam ve kısa çizgi; başında @ yok');
    return null;
  }
  const alias = `@${name}`;
  if ([...startNames, last].includes(name)) report(where, `${alias} motorun kendi adı`);
  else if (aliases.has(alias)) report(where, `${alias} daha önceki bir adımda verildi`);
  else return [alias];
  return null;
}

function checkWhere(
  where: unknown,
  fields: readonly string[] | null,
  place: string,
  report: Report,
) {
  if (!isData(where) || Object.keys(where).length === 0) {
    report(`${place}.where`, 'en az bir alan ve işleç bekleniyor');
    return;
  }
  for (const [field, test] of Object.entries(where)) {
    const at = `${place}.where.${field}`;
    if (fields && !fields.includes(field)) {
      report(at, `bu denetimin alanları: ${fields.join(', ')}`);
    }
    if (!isData(test) || Object.keys(test).length === 0) {
      report(at, `işleç bekleniyor: ${operators.join(', ')}`);
      continue;
    }
    onlyKeys(test, at, report, operators);
    if (test.lt !== undefined && !isNumber(test.lt)) report(at, 'lt sayı ister');
    if (test.gt !== undefined && !isNumber(test.gt)) report(at, 'gt sayı ister');
    if (test.in !== undefined && listOf(test.in).length === 0) report(at, 'in dolu liste ister');
    if (test.between !== undefined) {
      const [low, high] = listOf(test.between);
      if (!isVector(test.between, 2) || Number(low) >= Number(high)) {
        report(at, 'between [küçük, büyük] ister');
      }
    }
  }
}

function checkAuto(auto: unknown, aliases: ReadonlySet<string>, known: Known, report: Report) {
  const actions = listOf(auto);
  if (actions.length === 0) report('auto', 'en az bir işlem bekleniyor');
  actions.forEach((action, index) => {
    const where = `auto[${String(index)}]`;
    if (!isData(action)) {
      report(where, '{ "name", "params" } bekleniyor');
      return;
    }
    onlyKeys(action, where, report, ['ui' in action ? 'ui' : 'name', 'params']);
    if (!isData(action.params)) {
      report(where, 'params { } bekleniyor (boş olabilir)');
      return;
    }
    if ('ui' in action) {
      const fields = uiActions[String(action.ui)];
      if (!fields) report(where, `${String(action.ui)} diye bir ui işlemi yok`);
      else {
        onlyKeys(action.params, `${where}.params`, report, fields);
        for (const field of fields) {
          const value = action.params[field];
          if (field === 'side' ? !faceSides.includes(String(value)) : !isNumber(value)) {
            report(`${where}.params`, `${field} eksik ya da yanlış`);
          }
        }
      }
      return;
    }
    checkCommandName(action.name, where, known, report);
    const usable = index === 0 ? aliases : new Set([...aliases, `@${last}`]);
    for (const ref of refsIn(action.params)) checkRef(ref, usable, `${where}.params`, report);
    checkShapes(action.params, `${where}.params`, report);
  });
}

/** Points and faces that are described instead of given as numbers. */
function checkShapes(value: unknown, where: string, report: Report) {
  if (Array.isArray(value)) {
    for (const part of value) checkShapes(part, where, report);
  } else if (isData(value)) {
    if ('in' in value || 'freeCornerOf' in value) checkPlace(value, where, report);
    else if ('face' in value) checkFace(value, where, report);
    else for (const part of Object.values(value)) checkShapes(part, where, report);
  }
}
function checkPlace(value: Data, where: string, report: Report) {
  if ('freeCornerOf' in value) {
    onlyKeys(value, where, report, ['freeCornerOf']);
    if (!isRef(value.freeCornerOf)) report(where, '"freeCornerOf" @ad ister');
    return;
  }
  onlyKeys(value, where, report, ['in', 'at']);
  if (!isRef(value.in) || !isVector(value.at, 2, 3)) {
    report(where, 'yer { "in": "@ad", "at": [0–1, 0–1] } biçiminde olmalı');
  }
}
function checkFace(value: Data, where: string, report: Report) {
  onlyKeys(value, where, report, ['face', 'of', 'at']);
  if (!isRef(value.of) || !faceSides.includes(String(value.face))) {
    report(where, `yüz { "face": "${faceSides.join('|')}", "of": "@ad" } biçiminde olmalı`);
  }
  if (value.at !== undefined && !isVector(value.at, 3)) {
    report(where, 'yüzün yeri "at": [0–1, 0–1, 0–1] biçiminde olmalı');
  }
}

function checkHints(hints: unknown, aliases: ReadonlySet<string>, report: Report) {
  if (!isData(hints)) {
    report('viewport', '{ } bekleniyor');
    return;
  }
  onlyKeys(hints, 'viewport', report, ['focus', 'ghost', 'arrow', 'pick']);
  for (const ref of refsIn(hints)) checkRef(ref, aliases, 'viewport', report);
  const { focus, ghost, arrow, pick } = hints;
  const checkPoint = (value: unknown, where: string) => {
    if (isData(value)) checkPlace(value, where, report);
    else if (!isVector(value, 3)) report(where, '[x, y, z] ya da { "in", "at" } bekleniyor');
  };
  if (focus !== undefined && ![focus].flat().every(isRef)) {
    report('viewport.focus', '@ad ya da adların listesi bekleniyor');
  }
  if (ghost !== undefined) {
    if (!isData(ghost) || !isRef(ghost.of)) report('viewport.ghost', '"of" eksik');
    else {
      onlyKeys(ghost, 'viewport.ghost', report, ['of', 'size', 'position']);
      if (ghost.size !== undefined && !isVector(ghost.size, 3)) {
        report('viewport.ghost.size', '[x, y, z] bekleniyor');
      }
      if (ghost.position !== undefined) checkPoint(ghost.position, 'viewport.ghost.position');
    }
  }
  if (arrow !== undefined) {
    if (!isData(arrow)) report('viewport.arrow', '"from" ve "direction" bekleniyor');
    else {
      onlyKeys(arrow, 'viewport.arrow', report, ['from', 'direction']);
      checkPoint(arrow.from, 'viewport.arrow.from');
      checkPoint(arrow.direction, 'viewport.arrow.direction');
    }
  }
  if (pick !== undefined) {
    if (isData(pick)) checkFace(pick, 'viewport.pick', report);
    else report('viewport.pick', '{ "face", "of", "at"? } bekleniyor');
  }
}

function checkCommandName(name: unknown, where: string, known: Known, report: Report) {
  if (!isText(name) || (known.commands && !known.commands.has(name))) {
    report(where, `${String(name)} diye bir komut yok`);
  }
}

const isRef = (value: unknown): value is string =>
  isText(value) && /^(@[a-z][a-z0-9-]*|name:.+)$/.test(value);
function refsIn(value: unknown): string[] {
  if (typeof value === 'string') return /^(@|name:)/.test(value) ? [value] : [];
  if (Array.isArray(value)) return value.flatMap(refsIn);
  return isData(value) ? Object.values(value).flatMap(refsIn) : [];
}
function checkRef(ref: unknown, aliases: ReadonlySet<string>, where: string, report: Report) {
  if (!isRef(ref)) report(where, `${String(ref)} yerine "@ad" ya da "name:Ad" bekleniyor`);
  else if (ref.startsWith('@') && !aliases.has(ref)) {
    report(where, `${ref} daha önce verilmedi (önceki bir adımın bind alanı)`);
  }
}

function checkText(value: unknown, where: string, known: Known, report: Report) {
  if (!isData(value)) {
    report(where, '{ "tr", "en" } bekleniyor');
    return;
  }
  onlyKeys(value, where, report, languages);
  for (const language of languages) {
    const text = value[language];
    const at = `${where}.${language}`;
    if (!isText(text) || text.trim() === '') {
      report(at, 'metin eksik');
      continue;
    }
    if (!known.isDraft && text.startsWith(unwritten[language])) {
      report(at, 'taslaktan kalan yer: metni daha yazılmamış');
    }
    if (sentencesIn(text) > MOST_SENTENCES) report(at, 'en çok iki cümle olur');
    const parts = text.split('**');
    if (parts.length % 2 === 0) report(at, '** kapanmamış');
    for (const name of parts.filter((_, index) => index % 2 === 1)) {
      if (known.names && !known.names[language].has(name)) {
        report(at, `"${name}" arayüzde böyle yazmıyor (${language}.json)`);
      }
    }
  }
}

function oneOf(value: unknown, allowed: readonly string[], where: string, report: Report) {
  if (!allowed.includes(String(value))) report(where, `şunlardan biri: ${allowed.join(', ')}`);
}
function onlyKeys(value: Data, where: string, report: Report, allowed: readonly string[]) {
  for (const key of Object.keys(value)) {
    if (!allowed.includes(key)) report(where, `"${key}" alanı bilinmiyor`);
  }
}

/**
 * The order of the lessons. `lessons` are the parsed files by the name of their folder, which is
 * also the id.
 */
export function indexProblems(index: unknown, lessons: ReadonlyMap<string, unknown>): string[] {
  const problems: string[] = [];
  const report: Report = (where, problem) => problems.push(`${where}: ${problem}`);
  if (!isData(index)) return ['en dışta { } bekleniyor'];
  onlyKeys(index, 'index', report, ['$schema', 'categories']);
  const order: string[] = [];
  for (const [at, category] of listOf(index.categories).entries()) {
    const place = `categories[${String(at)}]`;
    if (!isData(category) || !isText(category.id)) {
      report(place, 'id, title ve lessons bekleniyor');
      continue;
    }
    onlyKeys(category, place, report, ['id', 'title', 'lessons']);
    checkText(category.title, `${place}.title`, {}, report);
    order.push(...listOf(category.lessons).map(String));
  }
  for (const id of new Set(order)) {
    if (!lessons.has(id)) report(id, 'index.json içinde var ama klasörü yok');
    if (order.indexOf(id) !== order.lastIndexOf(id)) report(id, 'index.json içinde iki kez var');
  }
  for (const [folder, lesson] of lessons) {
    if (!order.includes(folder)) report(folder, 'index.json içinde yok');
    if (!isData(lesson)) continue;
    if (lesson.id !== folder) report(folder, `id klasör adıyla aynı olmalı (${String(lesson.id)})`);
    for (const needed of listOf(lesson.requires).map(String)) {
      const [own, other] = [order.indexOf(folder), order.indexOf(needed)];
      if (other < 0) report(folder, `ön koşulu ${needed} diye bir ders yok`);
      else if (other >= own) report(folder, `ön koşulu ${needed} ondan önce gelmeli`);
    }
  }
  return problems;
}
