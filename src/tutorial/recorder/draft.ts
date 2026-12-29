/** Makes the draft of a lesson out of a recording. Only its texts are missing then. */
import i18next from 'i18next';
import type { Command, ObjectId, ObjectInfo } from '../../session';
import { translateDynamic } from '../../ui/i18n';
import type {
  AutoAction,
  Facts,
  Lesson,
  LessonStep,
  LessonText,
  Place,
  Ref,
  ViewportHints,
} from '../types';
import { startNames } from '../names';
import { unwritten } from '../validate';
import {
  conditionFor,
  isObjectKey,
  objectThatIsCarried,
  purposeOf,
  type Deed,
  type Names,
} from './conditions';
import type { Entry, Recording } from './log';
import { highlightOf, toolOf } from './tools';

type Vec3 = [number, number, number];

export interface Draft {
  lesson: Lesson;
  /** What each step does, as the program calls it. */
  names: readonly LessonText[];
}

/** What `startScene` is called; the author has to put that file beside the lesson. */
const START_SCENE = 'start.polyfinch';
/** The most steps of a `tip`; a guided lesson has more. */
const TIP_STEPS = 4;

export function draftLesson(recording: Recording): Draft {
  const works = worksOf(recording);
  const book = createBook(recording, works);
  let selected = selectedIn(recording.start);
  let picked: AutoAction[] = [];
  const steps = works.map((entries): LessonStep => {
    const deed = deedOf(entries);
    const { command, before, after } = deed;
    const needed = selectedIn(before);
    const isClickedFirst =
      before.edit === null &&
      deed.objects.length > 0 &&
      needed.length > 0 &&
      !same(needed, selected);
    selected = selectedIn(after);

    const step = book.stepOf(entries, deed, isClickedFirst);
    if (isClickedFirst && command.name !== 'selection.set') {
      const select: AutoAction = {
        name: 'selection.set',
        params: { objects: needed.map(book.refOf) },
      };
      step.auto?.unshift(select);
    }
    // Whoever has clicked beside it before still gets the right result.
    if (command.name.startsWith('mesh.')) step.auto?.unshift(...picked);
    picked = isPick(command) && step.auto && isRepeatable(step.auto) ? step.auto : [];
    return step;
  });
  dropUnusedNames(steps);

  const isAdvanced = works.flat().some((entry) => toolOf(entry)?.level === 'advanced');
  const lesson: Lesson = {
    ...{ id: '00-taslak', version: 1, kind: steps.length > TIP_STEPS ? 'guided' : 'tip' },
    title: toWrite('dersin adı', 'name of the lesson'),
    summary: toWrite('dersin sonunda ne yapılmış olur', 'what is made in the end'),
    minutes: Math.max(1, Math.round(steps.length * 0.8)),
    level: isAdvanced ? 'advanced' : 'basic',
    requires: [],
    ...(!isNewScene(recording.start) && { startScene: START_SCENE }),
    steps,
  };
  return { lesson, names: works.map((entries) => nameOf(entries)) };
}

/** As it goes into `lessons/`; `npm run format` gives it its final look. */
export const serializeDraft = ({ lesson }: Draft): string =>
  `${JSON.stringify({ $schema: '../schema.json', ...lesson }, null, 2)}\n`;

/** Whether this is what a new user sees: one cube of 1 m on the ground. Lessons begin with it. */
export function isNewScene({ objects, edit }: Facts): boolean {
  const [cube] = objects;
  if (!cube || objects.length > 1 || edit) return false;
  const { name, size, transform, pointCount } = cube;
  const isUntouched = name.key === 'shape.cube' && name.custom === null && pointCount === 8;
  return (
    isUntouched &&
    same(
      [size, transform.position, cube.degrees],
      [
        [1, 1, 1],
        [0, 0, 0],
        [0, 0, 0],
      ],
    )
  );
}

const toWrite = (tr: string, en: string): LessonText => ({
  ...{ tr: `${unwritten.tr} ${tr}`, en: `${unwritten.en} ${en}` },
});
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
const looksSame = (a: Facts, b: Facts) => {
  const withoutSelection = ({ objects }: Facts) =>
    objects.map((it) => ({ ...it, selected: false }));
  const parts = (facts: Facts) => [withoutSelection(facts), facts.materials, facts.edit];
  return same(parts(a), parts(b));
};
const selectedIn = ({ objects }: Facts) =>
  objects.flatMap(({ id, selected }) => (selected ? [id] : []));

// ---- What belongs together

/** Points, edges or faces are being chosen. */
const isPick = ({ name }: Command) => name.startsWith('edit.select');

/** Dragged again and again until it fits; it stays one thing to do. */
const adjustments = new Set<Command['name']>([
  ...(['mesh.move', 'mesh.rotate', 'mesh.resize', 'mesh.slide'] as const),
  ...(['mesh.inflate', 'mesh.relax'] as const),
]);

/** Entries with the same answer that follow each other are one step; null never is. */
function sortOf({ command }: Entry): string | null {
  if (isPick(command)) return 'pick';
  if (adjustments.has(command.name)) return command.name;
  const purpose = purposeOf(command);
  const isByHand = /^object\.(move|rotate|resize|set)/.test(command.name);
  return isByHand && purpose.length > 0
    ? `${purpose.join()} ${objectsIn(command)
        .sort((a, b) => a - b)
        .join()}`
    : null;
}

/** The entries of every step of the lesson. */
function worksOf({ start, entries }: Recording): Entry[][] {
  const works: Entry[][] = [];
  for (const entry of entries) {
    // What a tool works on is chosen in the step of the tool.
    if (entry.command.name === 'selection.set') continue;
    const last = works.at(-1);
    const sort = sortOf(entry);
    if (last && sort !== null && last[0] && sortOf(last[0]) === sort) last.push(entry);
    else works.push([entry]);
  }
  // Dragged away and back again.
  const kept = works.filter(([first, ...others]) => {
    const last = others.at(-1);
    return !first || !last || sortOf(first) === 'pick' || !looksSame(first.before, last.after);
  });
  // Unless nothing comes after it.
  const end = entries.at(-1);
  const old = selectedIn(kept.at(-1)?.at(-1)?.after ?? start);
  const chosen = end?.command.name === 'selection.set' ? selectedIn(end.after) : [];
  if (end && chosen.length > 0 && !same(chosen, old)) kept.push([end]);
  return kept;
}

function deedOf(entries: readonly Entry[]): Deed {
  const [first, last] = [entries[0], entries.at(-1)];
  if (!first || !last) throw new Error('A step without a command');
  const { before } = first;
  const { command, after } = last;
  const existing = new Set(before.objects.map(({ id }) => id));
  const objects = objectsIn(command).filter((id) => existing.has(id));
  return { command, objects, before, after };
}

function objectsIn({ params }: Command): ObjectId[] {
  const { object, objects } = params as { object?: unknown; objects?: unknown };
  const all: unknown[] = Array.isArray(objects) ? objects : [object];
  return all.filter((id) => typeof id === 'number');
}

/** Replaces what was selected before, instead of adding to it. */
const isFresh = ({ name, params }: Pick<Command, 'name'> & { params: object }) =>
  (name === 'edit.select' && (!('how' in params) || params.how === 'replace')) ||
  (name === 'edit.selectBy' && 'by' in params && ['all', 'nothing'].includes(String(params.by)));

/** Selects the same again, whatever has been done to the shape and to the selection since. */
function isRepeatable(auto: readonly AutoAction[]): boolean {
  const [first] = auto.filter((action) => 'name' in action && action.name !== 'edit.selectKind');
  // The numbers of points, edges and faces only count until the shape changes.
  return (
    first !== undefined && 'name' in first && isFresh(first) && !/[[,]\d/.test(JSON.stringify(auto))
  );
}

// ---- What things are called

function nameOf(entries: readonly Entry[]): LessonText {
  const last = entries.at(-1);
  if (!last) throw new Error('A step without a command');
  const { name } = last.command;
  const tool = toolOf(last);
  const key =
    name === 'edit.start' || name === 'edit.stop'
      ? `mode.${name === 'edit.start' ? 'edit' : 'object'}.name`
      : tool
        ? `${tool.i18nKey}.name`
        : `command.${name}`;
  const inLanguage = (language: 'tr' | 'en') =>
    translateDynamic(i18next.getFixedT(language), key, 'command.unknown');
  return { tr: inLanguage('tr'), en: inLanguage('en') };
}

const plainLetters: Record<string, string> = {
  ...{ ı: 'i', ş: 's', ğ: 'g', ç: 'c', ö: 'o', ü: 'u' },
};
/** "İçe Yüz" becomes `ice-yuz`. */
const slug = (text: string) =>
  text
    .toLocaleLowerCase('tr')
    .replace(/[ışğçöü]/g, (letter) => plainLetters[letter] ?? '')
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^[-\d]+|-+$/g, '');

/** Gives out every name once: `ayak`, `ayak-2`, `ayak-3`. */
function createNamer(taken: readonly string[]) {
  const used = new Set(taken);
  return (text: string, fallback: string) => {
    const base = slug(text) || fallback;
    let name = base;
    for (let number = 2; used.has(name); number += 1) name = `${base}-${String(number)}`;
    used.add(name);
    return name;
  };
}

interface Book extends Names {
  stepOf(entries: readonly Entry[], deed: Deed, isClickedFirst: boolean): LessonStep;
}

function createBook({ start, entries }: Recording, works: readonly Entry[][]): Book {
  const refs = new Map<ObjectId, Ref>();
  /** Of which object something is a copy. */
  const models = new Map<ObjectId, ObjectId>();
  const newAlias = createNamer([...startNames, 'last']);
  const newStepId = createNamer([]);
  let now: Facts = start;

  start.objects.forEach(({ id, name }, index) => {
    const place = startNames[index];
    if (index > 0 && name.custom !== null) refs.set(id, `name:${name.custom}`);
    else if (place !== undefined) refs.set(id, `@${place}`);
  });
  /** What the author has called it in the end, or what it is. */
  function wordFor({ id, name }: ObjectInfo): string {
    const latest = entries.flatMap(({ after }) => after.objects.filter((it) => it.id === id));
    const custom = latest.at(-1)?.name.custom;
    return custom ?? translateDynamic(i18next.getFixedT('tr'), name.key, 'object.unnamed');
  }

  // The validator complains about a name that nobody has given, so none of these stays unseen.
  const refOf = (id: ObjectId): Ref => refs.get(id) ?? `@adsiz-${String(id)}`;
  function alike(id: ObjectId): Ref[] {
    const model = (it: ObjectId) => models.get(it) ?? it;
    const own = now.objects.find((object) => object.id === id);
    const isLike = ({ size }: ObjectInfo) =>
      size.every((length, axis) => Math.abs(length - (own?.size[axis] ?? 0)) <= length * 0.01);
    const twins = now.objects.filter((object) => model(object.id) === model(id) && isLike(object));
    return [refOf(id), ...twins.flatMap((twin) => (twin.id === id ? [] : [refOf(twin.id)]))];
  }
  const names: Names = { refOf, alike };

  /** The name for what a step makes; only the first of several things can have one. */
  function bindNew({ command, objects, before, after }: Deed): string | null {
    const known = new Set(before.objects.map(({ id }) => id));
    const made = after.objects.filter(({ id }) => !known.has(id));
    const [first] = made;
    if (!first) return null;
    const [model] = objects;
    if (command.name === 'object.duplicate' && made.length === 1 && model !== undefined) {
      models.set(first.id, models.get(model) ?? model);
    }
    const alias = newAlias(wordFor(first), 'nesne');
    refs.set(first.id, `@${alias}`);
    return alias;
  }

  const numberOf = new Map(works.map((work, index) => [work[0], index]));
  return {
    ...names,
    stepOf(work, deed, isClickedFirst) {
      now = deed.before;
      const name = nameOf(work);
      const complete = conditionFor(deed, names);
      const { auto, viewport } = resultOf(work, deed, names);
      const bind = bindNew(deed);
      const [chosen, ...others] = selectedIn(deed.before);
      const isOneClicked = isClickedFirst && chosen !== undefined && others.length === 0;
      const hints: ViewportHints = { ...(isOneClicked && { focus: refOf(chosen) }), ...viewport };
      const highlight = highlightOf(work, isClickedFirst);
      return {
        id: newStepId(name.tr, `adim-${String((numberOf.get(work[0]) ?? 0) + 1)}`),
        text: toWrite(`**${name.tr}**`, `**${name.en}**`),
        hint: toWrite('ipucu', 'hint'),
        ...(highlight.length > 0 && { highlight }),
        ...(Object.keys(hints).length > 0 && { viewport: hints }),
        // Only a command can give a name.
        complete: bind !== null && complete.type === 'command' ? { ...complete, bind } : complete,
        auto,
      };
    },
  };
}

/** A name that no later step uses would only make the engine more careful than it has to be. */
function dropUnusedNames(steps: LessonStep[]) {
  steps.forEach(({ complete }, index) => {
    if (complete.type !== 'command' || complete.bind === undefined) return;
    const rest = JSON.stringify(steps.slice(index + 1));
    if (!rest.includes(`"@${complete.bind}"`)) delete complete.bind;
  });
}

// ---- What is done for the user, and how it will look

type Result = { auto: AutoAction[]; viewport?: ViewportHints };

function resultOf(work: readonly Entry[], deed: Deed, names: Names): Result {
  if (isPick(deed.command)) return picking(work, deed, names);
  const exact = exactly(deed, names);
  if (exact) return exact;
  return {
    auto: joined(work.map(({ command }) => command)).map((command) => replay(command, names)),
  };
}

/** Shorter numbers, as somebody would write them; the core only keeps seven digits anyway. */
const tidy = (value: number) => (Math.abs(value) < 1e-6 ? 0 : Number(value.toPrecision(6)));

function tidied(value: unknown): unknown {
  if (typeof value === 'number') return Number.isInteger(value) ? value : tidy(value);
  if (Array.isArray(value)) return value.map(tidied);
  if (typeof value !== 'object' || value === null) return value;
  return Object.fromEntries(Object.entries(value).map(([key, inner]) => [key, tidied(inner)]));
}

function replay({ name, params }: Command, { refOf }: Names): AutoAction {
  const refs = Object.entries(params).map(([key, value]: [string, unknown]) => {
    if (isObjectKey(key) && typeof value === 'number') return [key, refOf(value)];
    if (key === 'objects' && Array.isArray(value)) {
      return [key, value.map((it: unknown) => (typeof it === 'number' ? refOf(it) : tidied(it)))];
    }
    return [key, tidied(value)];
  });
  return { name, params: Object.fromEntries(refs) as Record<string, unknown> };
}

/**
 * Where one object has ended up and how large it is, instead of all the ways there: this also
 * comes out right when the user's own object is a little different.
 */
function exactly({ command, objects, before, after }: Deed, { refOf }: Names): Result | null {
  const [id, ...others] = objects;
  if (id === undefined || others.length > 0 || purposeOf(command).length === 0) return null;
  if (!/^object\.(move|rotate|resize|set)/.test(command.name)) return null;
  const isOther = (object: ObjectInfo) => object.id !== id;
  const places = ({ objects: all }: Facts) => all.filter(isOther).map((it) => it.transform);
  // Something is attached to it and comes along.
  if (!same(places(before), places(after))) return null;
  const [old, now] = [before, after].map((facts) => facts.objects.find((it) => it.id === id));
  if (!old || !now || now.transform.scale.some((scale) => scale <= 0)) return null;

  const object = refOf(id);
  const auto: AutoAction[] = [];
  const ghost: ViewportHints['ghost'] = { of: object };
  if (!same(old.transform.rotation, now.transform.rotation)) {
    auto.push({ name: 'object.setRotation', params: { object, degrees: now.degrees.map(tidy) } });
  }
  if (!same(old.transform.scale, now.transform.scale)) {
    ghost.size = now.size.map(tidy) as Vec3;
    auto.push({ name: 'object.setSize', params: { object, size: ghost.size } });
  }
  if (!same(old.transform.position, now.transform.position)) {
    const carried = objectThatIsCarried({ command, objects, before, after })?.object;
    const position = now.transform.position.map(tidy) as Vec3;
    ghost.position = carried ? placeUnder(carried, position, refOf(carried.id)) : position;
    auto.push({ name: 'object.setPosition', params: { object, position: ghost.position } });
  }
  if (auto.length === 0) return null;
  return { auto, ...((ghost.size ?? ghost.position) && { viewport: { ghost } }) };
}

/** Told from the box of that object, so that it also fits when the user's is a little larger. */
function placeUnder({ boundsMin, boundsMax }: ObjectInfo, place: Vec3, owner: Ref): Place | Vec3 {
  const [x, y, z] = place.map((value, axis) => {
    const [low = 0, high = 0] = [boundsMin[axis], boundsMax[axis]];
    return high > low ? Number(((value - low) / (high - low)).toFixed(4)) : 0;
  });
  if (x === undefined || y === undefined || z === undefined) return place;
  return { in: owner, at: place[2] === 0 ? [x, y] : [x, y, z] };
}

/** Several drags with one tool are one, if they only add up. */
function joined(commands: Command[]): Command[] {
  const [first] = commands;
  if (first?.name !== 'object.move' && first?.name !== 'mesh.move') return commands;
  const isPlain = (command: Command): command is typeof first =>
    command.name === first.name && !('soft' in command.params && command.params.soft);
  if (!commands.every(isPlain)) return commands;
  const sum = (axis: 0 | 1 | 2) =>
    commands.reduce((total, { params }) => total + params.offset[axis], 0);
  return [{ ...first, params: { ...first.params, offset: [sum(0), sum(1), sum(2)] } } as Command];
}

/** The last choice, and how it came about when it was put together out of several clicks. */
function picking(work: readonly Entry[], deed: Deed, names: Names): Result {
  let auto: AutoAction[] = [];
  let kind: AutoAction[] = [];
  for (const { command, sides } of work) {
    const action = replay(command, names);
    if (command.name === 'edit.selectKind') {
      kind = [action];
      auto.push(action);
      continue;
    }
    if (isFresh(command)) auto = [...kind];
    const edited = deed.after.edit?.object;
    if (
      command.name === 'edit.select' &&
      'faces' in command.params.elements &&
      edited !== undefined
    ) {
      const faces = command.params.elements.faces.map((face) => {
        const side = sides.get(face);
        return side ? { face: side, of: names.refOf(edited) } : face;
      });
      auto.push({ name: command.name, params: { ...command.params, elements: { faces } } });
    } else auto.push(action);
  }
  const last = auto.at(-1);
  const [face, ...others] =
    last && 'name' in last && last.name === 'edit.select'
      ? ((last.params.elements as { faces?: unknown[] }).faces ?? [])
      : [];
  const isOne = others.length === 0 && deed.after.edit?.selected === 1 && typeof face === 'object';
  return { auto, ...(isOne && { viewport: { pick: face as ViewportHints['pick'] } }) };
}
