import { ArrowDown, ArrowUp, ChevronDown, Trash2, TriangleAlert } from 'lucide-react';
import { Fragment, useEffect, useRef, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import type { Command, CoreSession, Modifier, ModifierInfo, ObjectInfo } from '../../session';
import { Hint } from '../components/Hint';
import { formatCount } from '../i18n/numbers';
import { useUi } from '../state/store';
import { watchLinks } from '../tools/links';
import { tools, type ToolContext } from '../tools/registry';
import { attempt } from '../tools/runTool';
import { ToolChoices } from '../tools/ToolChoices';
import { ChoiceRow } from './ChoiceRow';
import { effectChoices, effectValues } from './effectFields';
import { PartnerField } from './PartnerField';
import { SlidingValue } from './SlidingValue';

const addEffect = tools.find(({ id }) => id === 'addEffect');

interface EffectsProps {
  session: CoreSession;
  context: ToolContext | null;
  object: ObjectInfo;
}

/** The steps on top of an object, in the order in which they are applied. */
export function Effects({ session, context, object }: EffectsProps) {
  const { t } = useTranslation();
  const { modifiers } = object;
  const count = modifiers.length;
  /** Only one at a time shows its settings, and a new one does so by itself. */
  const [open, setOpen] = useState({ count, index: count - 1 });
  if (open.count !== count) {
    const index = count > open.count ? count - 1 : Math.min(open.index, count - 1);
    setOpen({ count, index });
  }
  const opened = useRef<HTMLLIElement>(null);
  const seen = useRef(open);
  useEffect(() => {
    if (seen.current === open) return;
    seen.current = open;
    // In a low window the end of the panel is out of sight.
    opened.current?.scrollIntoView({ block: 'nearest' });
  }, [open]);

  const execute = (command: Command) => {
    attempt(() => {
      watchLinks(session, () => session.execute(command));
    });
  };
  /** The button that was pressed belongs to another effect now, or is gone. */
  const focusOn = (...tutorialIds: string[]) => {
    requestAnimationFrame(() => {
      const [button] = tutorialIds.flatMap((id) => {
        const found = document.querySelector<HTMLButtonElement>(`[data-tutorial-id="${id}"]`);
        return found && !found.disabled ? [found] : [];
      });
      button?.focus();
    });
  };
  const move = (index: number, to: number, direction: 'up' | 'down', withKeys: boolean) => {
    execute({ name: 'modifier.move', params: { objects: [object.id], index, to } });
    setOpen({ count, index: open.index === index ? to : open.index === to ? index : open.index });
    const other = direction === 'up' ? 'down' : 'up';
    if (withKeys) focusOn(`effect.${to + 1}.${direction}`, `effect.${to + 1}.${other}`);
  };

  return (
    <section aria-label={t('effect.title')} className="flex flex-col gap-1.5">
      <h4 aria-hidden className="text-small font-semibold text-soft">
        {t('effect.title')}
      </h4>
      {count > 0 && (
        <ol className="flex flex-col gap-1.5">
          {modifiers.map((info, index) => {
            const { modifier, enabled, problem } = info;
            const name = t(`effect.kind.${modifier.kind}`);
            const id = `effect.${index + 1}`;
            const isOpen = open.index === index;
            const on = { objects: [object.id], index };
            return (
              // Effects have no name of their own: their place in the row is all there is.
              <li
                key={index}
                ref={isOpen ? opened : undefined}
                className="rounded-lg border border-line"
              >
                <div className="flex items-center pl-2">
                  <Hint title={t(enabled ? 'effect.switchOff' : 'effect.switchOn', { name })}>
                    <input
                      type="checkbox"
                      checked={enabled}
                      aria-label={t('effect.on', { name })}
                      data-tutorial-id={`${id}.on`}
                      onChange={({ target }) => {
                        const params = { ...on, enabled: target.checked };
                        execute({ name: 'modifier.setEnabled', params });
                      }}
                      className="size-4 shrink-0 cursor-pointer accent-accent"
                    />
                  </Hint>
                  <button
                    type="button"
                    aria-expanded={isOpen}
                    data-tutorial-id={`${id}.settings`}
                    onClick={() => {
                      setOpen({ count, index: isOpen ? -1 : index });
                    }}
                    className={`flex min-h-8 grow items-center gap-1 rounded-lg px-2 text-left font-medium hover:bg-raised ${enabled ? '' : 'text-soft'}`}
                  >
                    {name}
                    <ChevronDown
                      size={14}
                      aria-hidden
                      className={`shrink-0 text-soft ${isOpen ? '' : '-rotate-90'}`}
                    />
                  </button>
                  {count > 1 && (
                    <>
                      <RowButton
                        name={t('effect.up', { name })}
                        help={t('effect.order')}
                        tutorialId={`${id}.up`}
                        disabled={index === 0}
                        onPress={(withKeys) => {
                          move(index, index - 1, 'up', withKeys);
                        }}
                      >
                        <ArrowUp size={16} aria-hidden />
                      </RowButton>
                      <RowButton
                        name={t('effect.down', { name })}
                        help={t('effect.order')}
                        tutorialId={`${id}.down`}
                        disabled={index === count - 1}
                        onPress={(withKeys) => {
                          move(index, index + 1, 'down', withKeys);
                        }}
                      >
                        <ArrowDown size={16} aria-hidden />
                      </RowButton>
                    </>
                  )}
                  <RowButton
                    name={t('effect.remove', { name })}
                    help={t('effect.removeHelp')}
                    tutorialId={`${id}.remove`}
                    onPress={(withKeys) => {
                      execute({ name: 'modifier.remove', params: on });
                      // The others are not to open by themselves.
                      const next = open.index > index ? open.index - 1 : open.index;
                      setOpen({ count: count - 1, index: isOpen ? -1 : next });
                      if (withKeys) focusOn(`${id}.remove`, 'tool.addEffect');
                    }}
                  >
                    <Trash2 size={16} aria-hidden />
                  </RowButton>
                </div>
                {problem && (
                  <p
                    data-tutorial-id={`${id}.problem`}
                    className="flex gap-2 border-t border-line p-2 text-small"
                  >
                    <TriangleAlert size={16} aria-hidden className="mt-0.5 shrink-0 text-accent" />
                    {t(`effect.problem.${problem}`)}
                  </p>
                )}
                {isOpen && (
                  <EffectSettings
                    {...{ session, object, info, id }}
                    set={(next) => ({ name: 'modifier.set', params: { ...on, modifier: next } })}
                    onMakePermanent={(withKeys) => {
                      execute({ name: 'modifier.makePermanent', params: on });
                      if (withKeys) focusOn('tool.addEffect');
                    }}
                  />
                )}
              </li>
            );
          })}
        </ol>
      )}
      {addEffect && (
        <ToolChoices
          {...{ tool: addEffect, context }}
          side="left"
          iconSize={18}
          className="tool-row"
        />
      )}
    </section>
  );
}

interface EffectSettingsProps {
  session: CoreSession;
  object: ObjectInfo;
  info: ModifierInfo;
  /** Beginning of the tutorial ids. */
  id: string;
  set: (modifier: Modifier) => Command;
  onMakePermanent: (withKeys: boolean) => void;
}

function EffectSettings(props: EffectSettingsProps) {
  const { session, object, info, id, set, onMakePermanent } = props;
  const { t } = useTranslation();
  const settings = useUi((state) => state.settings);
  const { modifier } = info;
  return (
    <div className="flex flex-col gap-2 border-t border-line p-2">
      {modifier.kind === 'combine' && (
        <PartnerField
          {...{ session, modifier }}
          object={object.id}
          tutorialId={`${id}.partner`}
          onChange={(next) => {
            attempt(() => {
              session.execute(set(next));
            });
          }}
        />
      )}
      {effectChoices(modifier).map((choice) => (
        <ChoiceRow
          key={choice.id}
          {...{ choice }}
          tutorialId={`${id}.${choice.id}`}
          onChange={(value) => {
            attempt(() => {
              session.execute(set(choice.with(value)));
            });
          }}
        />
      ))}
      {effectValues(info, object.transform.scale, settings).map((value) => (
        <Fragment key={value.id}>
          <SlidingValue
            {...{ session }}
            label={value.axis ? `${t(value.label)} ${value.axis}` : t(value.label)}
            {...{ value: value.value, quantity: value.quantity, range: value.range }}
            set={(next) => set(value.with(next))}
            tutorialId={`${id}.${value.id}`}
          />
          {value.ready && value.ready.length > 0 && (
            <div role="group" aria-label={t('effect.ready')} className="flex gap-1">
              {value.ready.map((number) => (
                <button
                  key={number}
                  type="button"
                  data-tutorial-id={`${id}.${value.id}.${String(number)}`}
                  aria-pressed={number === value.value}
                  onClick={() => {
                    attempt(() => {
                      session.execute(set(value.with(number)));
                    });
                  }}
                  className="button ready-number min-w-0 grow px-1"
                >
                  {formatCount(number, settings.language)}
                </button>
              ))}
            </div>
          )}
        </Fragment>
      ))}
      {info.enabled && (
        <Hint
          title={t('effect.makePermanent')}
          description={t('effect.makePermanentHelp')}
          side="left"
        >
          <button
            type="button"
            data-tutorial-id={`${id}.makePermanent`}
            onClick={({ detail }) => {
              onMakePermanent(detail === 0);
            }}
            className="button"
          >
            {t('effect.makePermanent')}
          </button>
        </Hint>
      )}
    </div>
  );
}

interface RowButtonProps {
  name: string;
  help: string;
  tutorialId: string;
  disabled?: boolean;
  /** Whether it was pressed on the keyboard, which then needs a place to go on from. */
  onPress: (withKeys: boolean) => void;
  children: ReactNode;
}

function RowButton({ name, help, tutorialId, disabled, onPress, children }: RowButtonProps) {
  return (
    <Hint title={name} description={help} side="left">
      <button
        type="button"
        aria-label={name}
        data-tutorial-id={tutorialId}
        {...{ disabled }}
        onClick={({ detail }) => {
          onPress(detail === 0);
        }}
        className="icon-button text-soft disabled:opacity-40"
      >
        {children}
      </button>
    </Hint>
  );
}
