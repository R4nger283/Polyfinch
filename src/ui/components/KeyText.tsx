/** Draws `[Shift] + drag` with the bracketed parts as keys, so translators keep the word order. */
export function KeyText({ text }: { text: string }) {
  return text.split(/(\[[^\]]+\])/).map((part, index) =>
    part.startsWith('[') ? (
      <kbd key={index} className="key">
        {part.slice(1, -1)}
      </kbd>
    ) : (
      part
    ),
  );
}
