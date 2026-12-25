import { KeyText } from '../../ui/components/KeyText';
import type { Language } from '../../ui/i18n/language';
import type { LessonText } from '../types';

/** `**Name**` is written on the screen just like that, `[Shift]` is a key. */
export function RichText({ text, language }: { text: LessonText; language: Language }) {
  return text[language].split('**').map((part, index) =>
    index % 2 === 1 ? (
      <strong key={index} className="font-semibold">
        {part}
      </strong>
    ) : (
      <KeyText key={index} text={part} />
    ),
  );
}
