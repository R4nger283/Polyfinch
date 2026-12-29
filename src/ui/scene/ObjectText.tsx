import { useEffect, useId, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { CommandParams, CoreSession, ObjectId, Text } from '../../session';
import { Segments } from '../components/Choices';
import { ValueField } from '../components/ValueField';
import type { Quantity } from '../i18n/numbers';
import { attempt } from '../tools/runTool';

interface ObjectTextProps {
  session: CoreSession;
  object: ObjectId;
  text: Text;
  length: Quantity;
}

/** What a text says, and how its letters look. */
export function ObjectText({ session, object, text, length }: ObjectTextProps) {
  const { t } = useTranslation();
  const alignLabel = useId();
  const change = (next: Omit<CommandParams<'text.set'>, 'object'>) => {
    session.execute({ name: 'text.set', params: { object, ...next } });
  };
  return (
    <section aria-label={t('object.text.title')} className="flex flex-col gap-2">
      <h4 aria-hidden className="text-small font-semibold text-soft">
        {t('object.text.title')}
      </h4>
      <WordsField {...{ session, object }} words={text.words} />
      {(['size', 'depth'] as const).map((part) => (
        <div key={part} className="flex items-center justify-between gap-3">
          <span aria-hidden className="text-soft">
            {t(`object.text.${part}`)}
          </span>
          <span className="w-36 shrink-0">
            <ValueField
              steppers
              label={t(`object.text.${part}`)}
              value={text[part]}
              quantity={length}
              onChange={(next) => {
                change({ [part]: next });
              }}
              tutorialId={`object.text.${part}`}
            />
          </span>
        </div>
      ))}
      {text.words.trim().includes('\n') && (
        <div
          role="radiogroup"
          aria-labelledby={alignLabel}
          className="flex flex-col items-start gap-1"
        >
          <span id={alignLabel} className="text-soft">
            {t('object.text.align')}
          </span>
          <Segments
            tutorialId="object.text.align"
            value={text.align ?? 'center'}
            choices={(['left', 'center', 'right'] as const).map((value) => ({
              value,
              text: t(`object.text.${value}`),
            }))}
            onChange={(align) => {
              attempt(() => {
                change({ align });
              });
            }}
          />
        </div>
      )}
    </section>
  );
}

interface WordsFieldProps {
  session: CoreSession;
  object: ObjectId;
  words: string;
}

/**
 * The letters in the 3D view follow every key. All that is typed until the field is left is one
 * step; Esc takes it back.
 */
function WordsField({ session, object, words }: WordsFieldProps) {
  const { t } = useTranslation();
  const [typed, setTyped] = useState<string | null>(null);
  const isPreviewing = useRef(false);

  const end = (finish: () => void) => {
    if (!isPreviewing.current) return;
    isPreviewing.current = false;
    attempt(finish);
  };
  const settle = () => {
    end(() => {
      session.commit();
    });
  };
  const giveUp = () => {
    end(() => {
      session.cancel();
    });
  };
  const latest = useRef(settle);
  useEffect(() => {
    latest.current = settle;
  });
  // The panel may go away while someone types.
  useEffect(
    () => () => {
      latest.current();
      setTyped(null);
    },
    [],
  );

  return (
    <textarea
      aria-label={t('object.text.words')}
      autoComplete="off"
      spellCheck={false}
      data-tutorial-id="object.text.words"
      rows={Math.min(Math.max((typed ?? words).split('\n').length, 2), 5)}
      value={typed ?? words}
      onChange={({ currentTarget }) => {
        // Some keyboards send the dots of a letter on their own.
        const next = currentTarget.value.normalize('NFC');
        setTyped(currentTarget.value);
        // Nothing at all cannot be shown; most likely new words are about to come.
        if (next.trim() === '') giveUp();
        else {
          attempt(() => {
            session.preview({ name: 'text.set', params: { object, words: next } });
            isPreviewing.current = true;
          });
        }
      }}
      onBlur={() => {
        settle();
        setTyped(null);
      }}
      onKeyDown={(event) => {
        if (event.key !== 'Escape') return;
        event.stopPropagation();
        giveUp();
        setTyped(null);
        event.currentTarget.blur();
      }}
      className="field resize-none py-1.5"
    />
  );
}
