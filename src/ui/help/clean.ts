/** Everything up to a character that no file name has, because names may contain spaces. */
const NAME = '[^:"<>|?*\\r\\n]*';
const paths = [
  // \\?\C:\…, \\?\UNC\server\…, \\?\Volume{…}\…: how Windows itself writes places.
  new RegExp(`\\\\{2,}[?.]\\\\+(?:[A-Za-z]:)?${NAME}`, 'g'),
  // C:\Users\…, with / and with doubled backslashes; not the end of "http:".
  new RegExp(`(?<![A-Za-z])[A-Za-z]:[\\\\/]${NAME}`, 'g'),
  // \\server\folder\…
  new RegExp(`\\\\{2,}[^\\\\/:"<>|?*\\s]+\\\\${NAME}`, 'g'),
  new RegExp(`(?<![\\w.:/])/(?:home|Users)/${NAME}`, 'g'),
];
/** Where the source code of a library lies; which file it is matters when something crashed. */
const library = /[\\/]registry[\\/]+src[\\/]+[^\\/]+[\\/]+(.*)$/;

const models = 'polyfinch(?:\\.bak)?|glb|gltf|bin|obj|mtl|stl|3mf|ply|fbx|dae|blend';
const pictures = 'png|jpe?g|jfif|webp|gif|bmp|tiff?|hei[cf]|avif|tga|hdr|exr|svg|psd|ico';
/**
 * A model or a picture without its folder. Nothing shows where a name with spaces begins, so it is
 * everything since the last character that no name has. Our own messages put names behind ": ".
 */
const file = new RegExp(
  `(?<![^\\\\/:"<>|?*\\r\\n])(\\s*)[^\\\\/:"<>|?*\\r\\n]*\\.(?:${models}|${pictures})\\b`,
  'gi',
);
/** `[2026-12-24][00:19:18][interface][ERROR] `, which the log puts before every message. */
const lineStart = /^(?:\[[\d-]+\])?\[\d\d:\d\d:\d\d\](?:\[[\w:.-]+\])+ /;

/**
 * Takes places and names out of a text that others may read. Rather too much than too little: a
 * path may swallow the end of its line, a file name what stands before it. `names` are those of
 * the user's files.
 */
export function clean(text: string, names: readonly string[] = []): string {
  const start = lineStart.exec(text)?.[0] ?? '';
  let cleaned = text.slice(start.length);
  for (const path of paths) {
    cleaned = cleaned.replace(path, (found) => {
      const kept = library.exec(found)?.[1];
      return kept ? `<path>/${kept}` : '<path>';
    });
  }
  // Before the names: "Masa" alone would cut "Ayşe Masa.glb" in two.
  cleaned = cleaned.replace(file, '$1<file>');
  // The longest first, so that nothing is left of "chair 2" after "chair".
  for (const name of [...names].sort((a, b) => b.length - a.length)) {
    if (name.trim().length < 2) continue;
    const literal = name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    const whole = new RegExp(`(?<![\\p{L}\\p{N}])${literal}(?![\\p{L}\\p{N}])`, 'giu');
    cleaned = cleaned.replace(whole, '<name>');
  }
  return start + cleaned;
}
