import { describe, expect, it } from 'vitest';
import schema from '../../lessons/schema.json';
import { checks, operators } from './checks';
import type { Lesson } from './types';
import { indexProblems, lessonProblems, sentencesIn, uiActionNames, type Known } from './validate';

const known: Known = {
  commands: new Set(['object.add', 'object.move']),
  targets: (id) => id.startsWith('tool.') || id.startsWith('scene.object.'),
  names: { tr: new Set(['Küp']), en: new Set(['Cube']) },
  files: new Set(['lesson.json']),
};
const text = { tr: '**Küp** ekle.', en: 'Add a **Cube**.' };
const sound: Lesson = {
  ...{ id: '09-deneme', version: 1, kind: 'tip', title: text, summary: text, minutes: 1 },
  ...{ level: 'basic', requires: [] },
  steps: [
    {
      ...{ id: 'ekle', text, highlight: ['tool.addCube'] },
      complete: {
        ...{ type: 'command', name: 'object.add', bind: 'kup' },
        where: { 'shape.kind': { eq: 'cube' } },
      },
      auto: [{ name: 'object.add', params: { position: { in: '@start', at: [0, 1] } } }],
    },
    {
      ...{ id: 'tasi', text, hint: text, highlight: ['scene.object.@kup'] },
      viewport: { focus: '@kup', pick: { face: 'top', of: '@kup' } },
      complete: {
        type: 'scene',
        ...{ check: 'object.place', target: '@kup', where: { moved: { gt: 0.1 } } },
      },
      auto: [{ name: 'object.move', params: { objects: ['@kup'], offset: [1, 0, 0] } }],
    },
    { id: 'son', text, complete: { type: 'manual' } },
  ],
};

/** The sentences about a copy of the sound lesson in which something was changed. */
function problemsWith(change: (lesson: Lesson, steps: Record<string, unknown>[]) => void) {
  const lesson = structuredClone(sound);
  change(lesson, lesson.steps as unknown as Record<string, unknown>[]);
  return lessonProblems(lesson, known);
}

describe('lessonProblems', () => {
  it('has nothing to say about a sound lesson', () => {
    expect(lessonProblems(sound, known)).toEqual([]);
  });

  it('wants both languages and short texts', () => {
    expect(
      problemsWith((_, [first]) => {
        if (first) first.text = { tr: 'Bir. İki. Üç.' };
      }),
    ).toEqual([
      'adım 1 (ekle) · text.tr: en çok iki cümle olur',
      'adım 1 (ekle) · text.en: metin eksik',
    ]);
    expect([sentencesIn('0,5 cm yaz. Sonra dur!'), sentencesIn('Bas…')]).toEqual([2, 1]);
    expect(sentencesIn('**Hazır mı?** satırına, sonra **Kaydet…** düğmesine bas. Bitti!')).toBe(2);
  });

  it('knows what is written on the screen', () => {
    expect(
      problemsWith((lesson) => {
        lesson.title = { tr: '**Küre** ekle', en: 'Add a **Cube' };
      }),
    ).toEqual(['title.tr: "Küre" arayüzde böyle yazmıyor (tr.json)', 'title.en: ** kapanmamış']);
  });

  it('knows commands, places on the screen and files', () => {
    expect(
      problemsWith((lesson, [first]) => {
        lesson.startScene = 'start.polyfinch';
        if (!first) return;
        first.highlight = ['button.cube'];
        first.auto = [{ name: 'object.explode', params: {} }];
      }),
    ).toEqual([
      'startScene: start.polyfinch ders klasöründe yok',
      'adım 1 (ekle) · highlight: button.cube arayüzde yok',
      'adım 1 (ekle) · auto[0]: object.explode diye bir komut yok',
    ]);
  });

  it('knows where on a face to look, and how a lesson about printing begins', () => {
    const picked = (at: unknown) =>
      problemsWith((_, [, second]) => {
        if (second) second.viewport = { pick: { face: 'top', of: '@kup', at } };
      });
    expect(picked([0.5, 0.9, 1])).toEqual([]);
    expect(picked([0.5, 0.9])).toEqual([expect.stringContaining('"at": [0–1, 0–1, 0–1]')]);
    const begins = (change: object) =>
      problemsWith((lesson) => {
        Object.assign(lesson, change);
      });
    expect(begins({ forPrinting: true })).toEqual([]);
    expect(begins({ forPrinting: false })).toHaveLength(1);
    expect(begins({ forPrinting: true, startScene: 'lesson.json' })).toHaveLength(1);
  });

  it('knows the further objects of a scene that is there from the beginning', () => {
    const withSecond = (scene: object) =>
      problemsWith((lesson, [, second]) => {
        Object.assign(lesson, scene);
        if (second) second.viewport = { focus: ['@start', '@start-2'] };
      });
    expect(withSecond({ startScene: 'lesson.json' })).toEqual([]);
    // A new document has one cube and nothing else.
    expect(withSecond({})).toEqual([expect.stringContaining('@start-2 daha önce verilmedi')]);
    expect(
      problemsWith((_, [first]) => {
        if (first) first.complete = { type: 'command', name: 'object.add', bind: 'start-2' };
      }),
    ).toContain('adım 1 (ekle) · complete.bind: @start-2 motorun kendi adı');
  });

  it('lets a name be used only after the step that gives it', () => {
    const problems = problemsWith((lesson) => lesson.steps.reverse());
    expect(problems.filter((problem) => problem.includes('@kup daha önce verilmedi'))).toHaveLength(
      5,
    );
    expect(
      problemsWith((_, [first]) => {
        if (first) first.auto = [{ name: 'object.move', params: { objects: ['@last'] } }];
      }),
    ).toEqual([expect.stringContaining('@last daha önce verilmedi')]);
    expect(
      problemsWith((lesson) => {
        const [first] = lesson.steps;
        if (first?.complete.type === 'command') first.complete.bind = 'start';
      }),
    ).toContain('adım 1 (ekle) · complete.bind: @start motorun kendi adı');
  });

  it('wants "do it for me" for everything but steps that are read', () => {
    expect(
      problemsWith((_, [first, , last]) => {
        delete first?.auto;
        if (last) last.auto = [{ name: 'object.add', params: {} }];
      }),
    ).toEqual([
      'adım 1 (ekle) · auto: doğrulamalı adımda "Benim için yap" karşılığı bulunmalı',
      'adım 3 (son) · auto: yalnızca okunan (manual) adımda olmaz',
    ]);
  });

  it('checks conditions down to the fields and operators', () => {
    const about = (complete: unknown) =>
      problemsWith((_, [, second]) => {
        if (second) second.complete = complete;
      }).map((problem) => problem.replace('adım 2 (tasi) · ', ''));
    const target = '@kup';
    expect(about({ type: 'click' })).toEqual(['complete: click diye bir koşul türü yok']);
    expect(about({ type: 'scene', check: 'object.color', target, where: {} })).toEqual([
      'complete: object.color diye bir scene denetimi yok',
    ]);
    const check = 'object.gap';
    expect(about({ type: 'scene', check, target, where: { gap: { near: 1 } } })).toEqual([
      'complete.where.gap: "near" alanı bilinmiyor',
      'complete.other: undefined yerine "@ad" ya da "name:Ad" bekleniyor',
    ]);
    const where = { angle: { gt: 1 }, turns: { between: [2, 1] } };
    expect(about({ type: 'all', of: [{ type: 'ui', check: 'camera.turn', where }] })).toEqual([
      'complete: all en az iki koşul ister (of)',
      'complete.of[0].where.turns: bu denetimin alanları: angle',
      'complete.of[0].where.turns: between [küçük, büyük] ister',
    ]);
  });

  it('wants every part of a challenge to be a matter of the scene, with a hint', () => {
    const size = { type: 'scene', check: 'object.size', where: { z: { lt: 1 } } };
    const some = { type: 'some', as: 'tabla', of: [{ ...size, target: '@tabla' }] };
    const challenge = (part: Record<string, unknown>) =>
      problemsWith((lesson, steps) => {
        lesson.kind = 'challenge';
        const auto = [{ name: 'object.move', params: { objects: ['@start'] } }];
        steps.splice(0, 3, { id: 'tabla', text, hint: text, auto, complete: some, ...part });
      });
    expect(challenge({})).toEqual([]);
    expect(challenge({ hint: undefined, highlight: ['tool.addCube'] })).toEqual([
      'adım 1 (tabla) · highlight: alıştırmada yer gösterilmez',
      'adım 1 (tabla) · hint: alıştırmada her maddenin ipucu bulunmalı',
    ]);
    const added = { type: 'command', name: 'object.add' };
    expect(challenge({ complete: { type: 'any', of: [some, added] } })).toEqual([
      'adım 1 (tabla) · complete: alıştırma yalnızca sahneye bakar: scene, some, all, any',
    ]);
    const others = [added, { ...size, target: '@kup' }];
    expect(challenge({ complete: { ...some, as: 'last', of: others } })).toEqual([
      'adım 1 (tabla) · complete.as: @last motorun kendi adı',
      'adım 1 (tabla) · complete.of[0]: some içinde yalnızca scene olur',
      expect.stringContaining('complete.of[1].target: @kup'),
    ]);
    // The name is only known inside of it.
    const outside = { type: 'all', of: [some, { ...size, target: '@tabla' }] };
    expect(challenge({ complete: outside })).toEqual([
      expect.stringContaining('complete.of[1].target: @tabla'),
    ]);
  });

  it('notices misspelt and unknown fields, also those of videos', () => {
    expect(
      problemsWith((_, [first]) => {
        if (first) first.clip = 'clips/01.webm';
      }),
    ).toEqual(['adım 1 (ekle) · adım: "clip" alanı bilinmiyor']);
  });

  it('survives anything that is no lesson', () => {
    for (const value of [null, [], 'x', {}, { steps: [null, {}, { complete: { type: 'all' } }] }]) {
      expect(lessonProblems(value, known).length).toBeGreaterThan(0);
    }
  });
});

describe('indexProblems', () => {
  const index = (...lessons: string[]) => ({ categories: [{ id: 'a', title: text, lessons }] });
  const lesson = (id: string, ...requires: string[]) => [id, { id, requires }] as const;

  it('accepts lessons in the order in which they build on each other', () => {
    const lessons = new Map([lesson('01-a'), lesson('02-b', '01-a')]);
    expect(indexProblems(index('01-a', '02-b'), lessons)).toEqual([]);
  });

  it('reports missing folders, forgotten lessons and a wrong order', () => {
    const lessons = new Map([lesson('01-a', '02-b'), lesson('02-b', '07-x'), lesson('03-c')]);
    expect(indexProblems(index('01-a', '02-b', '04-d'), lessons)).toEqual([
      '04-d: index.json içinde var ama klasörü yok',
      '01-a: ön koşulu 02-b ondan önce gelmeli',
      '02-b: ön koşulu 07-x diye bir ders yok',
      '03-c: index.json içinde yok',
    ]);
  });
});

it('lessons/schema.json lists the same checks, operators and actions', () => {
  const { condition, test, action } = schema.$defs;
  const checksOf = (type: string) =>
    condition.oneOf.flatMap(({ properties }) => {
      const { type: own, check } = properties as { type: { const?: string }; check?: unknown };
      return own.const === type ? (check as { enum: string[] }).enum : [];
    });
  expect(checksOf('scene').sort()).toEqual(Object.keys(checks.scene).sort());
  expect(checksOf('ui').sort()).toEqual(Object.keys(checks.ui).sort());
  expect(Object.keys(test.properties)).toEqual([...operators]);
  const actions = action.oneOf.flatMap(({ properties }) =>
    'ui' in properties ? [properties.ui?.const] : [],
  );
  expect(actions).toEqual(uiActionNames);
});
