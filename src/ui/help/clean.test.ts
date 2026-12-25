import { describe, expect, it } from 'vitest';
import { clean } from './clean';

describe('clean', () => {
  it('takes whole paths out, in every form in which they reach the log', () => {
    for (const [line, cleaned] of [
      [
        String.raw`No backup of C:\Users\Ali Veli\Belgeler\masa modeli.polyfinch: access denied`,
        'No backup of <path>: access denied',
      ],
      [String.raw`\\?\D:\İşler\ev.glb: in use`, '<path>: in use'],
      [String.raw`{"path":"C:\\Users\\Ali\\ev.glb","n":1}`, '{"path":"<path>","n":1}'],
      [String.raw`\\okul-sunucu\ortak\Ayşe\ev.glb: gone`, '<path>: gone'],
      [String.raw`\\?\UNC\okul-sunucu\Ayşe\ev.glb: gone`, '<path>: gone'],
      [String.raw`{"path":"\\\\?\\UNC\\okul\\Ayşe\\ev.glb","n":1}`, '{"path":"<path>","n":1}'],
      [String.raw`\\?\Volume{4c1b-02}\Ayşe\ev.glb: gone`, '<path>: gone'],
      ['at file:///C:/Users/Ali/index.js:3:4', 'at file:///<path>:3:4'],
      ['/home/ali/model.stl: gone', '<path>: gone'],
      // Nothing shows where this one ends.
      [String.raw`C:\Users\Ali\a b.jsonl ends in a damaged line`, '<path>'],
    ] as const) {
      expect(clean(line)).toBe(cleaned);
    }
  });

  it('keeps what tells where the program went wrong', () => {
    for (const line of [
      'at draw (http://tauri.localhost/assets/index-BsFDoekA.js:12:3456)',
      String.raw`panicked at src-tauri\src\logging.rs:12:5`,
      'panicked at /rustc/abc/library/core/src/option.rs:1:2',
      'RuntimeError: unreachable at polyfinch_core_bg.wasm:0x1234',
      '[2026-12-24][00:19:18][interface][ERROR] ratio 16:9 and/or 1/2',
    ]) {
      expect(clean(line)).toBe(line);
    }
    const library = String.raw`at C:\Users\Ali\.cargo\registry\src\index.crates.io-19\tao-0.38.0\src\x.rs:7:1`;
    expect(clean(library)).toBe(String.raw`at <path>/tao-0.38.0\src\x.rs:7:1`);
  });

  it('takes the names of files out where they stand alone', () => {
    for (const name of [
      'chair.polyfinch',
      'sandalye.polyfinch.bak',
      'Ali Veli odası.glb',
      "Ayşe'nin odası (2) [son].STL",
      ...['webp', 'jfif', 'gif', 'bmp', 'heic', 'avif', 'tiff', 'tif'].map((end) => `Ali V.${end}`),
    ]) {
      expect(clean(`file.notFound: ${name}`), name).toBe('file.notFound: <file>');
      expect(clean(`could not read "${name}": gone`), name).toBe('could not read "<file>": gone');
    }
    // A name may contain spaces, so nothing shows where this one begins.
    expect(clean('the model Ali Veli.glb is empty')).toBe('<file> is empty');
    // What the log writes before every message is not part of it.
    const start = '[2026-12-24][00:19:18][interface][ERROR] ';
    expect(clean(`${start}Ali Veli.glb is empty`, ['19', 'error'])).toBe(`${start}<file> is empty`);
    expect(clean('[00:19:18][WARN] Ali Veli.glb')).toBe('[00:19:18][WARN] <file>');
    expect(clean('Ayşe İçin Masa was open, masa 2 too', ['masa', 'Ayşe İçin Masa', 'masa 2'])).toBe(
      '<name> was open, <name> too',
    );
    // The name of one file inside the name of another.
    expect(clean('gone: Ali Veli Masa.glb', ['Masa'])).toBe('gone: <file>');
    // Not inside of other words, and not when it is hardly a name.
    expect(clean('evlat a+b (x)', ['ev', 'a', '(x)'])).toBe('evlat a+b <name>');
  });
});
