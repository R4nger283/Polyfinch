import { Dices } from 'lucide-react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { Command, CoreSession } from '../../session';
import { ValueField } from '../components/ValueField';
import { translateDynamic } from '../i18n';
import { isLengthUnit, type LengthUnit } from '../i18n/numbers';
import { useUi } from '../state/store';
import { anySeed } from '../tools/formTools';
import { watchLinks } from '../tools/links';
import { attempt } from '../tools/runTool';
import { adjustableChoices, adjustableValues } from './adjustable';
import { ChoiceRow } from './ChoiceRow';
import { useSessionValue } from './useSessionValue';

const readAdjustable = (session: CoreSession) => session.history().adjustable;

/** Whether something is stretched that keeps its proportions. */
const resizesPicture = (session: CoreSession, command: Command) =>
  command.name === 'object.resize' &&
  session.objects().some(({ id, image }) => image && command.params.objects.includes(id));

/** The numbers of what was done last. Changing one repeats the action instead of adding a step. */
export function LastOperation({ session }: { session: CoreSession }) {
  const { t } = useTranslation();
  const settings = useUi((state) => state.settings);
  const command = useSessionValue(session, readAdjustable);
  /** In which a length was shown before it was changed: 0 stays in it, and so does what follows. */
  const [last, setLast] = useState<{ name: string; unit: LengthUnit } | null>(null);
  const unitAtZero = last && last.name === command?.name ? last.unit : 'm';
  const values = command
    ? adjustableValues(command, settings, resizesPicture(session, command), unitAtZero)
    : [];
  const faces = session.editInfo()?.selectedFaces ?? 0;
  const choices = command ? adjustableChoices(command, faces, settings.level) : [];
  if (!command || values.length + choices.length === 0) {
    return (
      <p className="text-small text-soft">
        {t(command ? 'panel.lastOperation.nothing' : 'panel.lastOperation.empty')}
      </p>
    );
  }
  return (
    <div className="flex flex-col gap-2">
      <h3 className="font-medium">
        {translateDynamic(t, `command.${command.name}`, 'command.unknown')}
      </h3>
      {values.map((adjustable) => {
        const { id, label, axis, value, quantity, isChance } = adjustable;
        const name = axis ? `${t(label)} ${axis}` : t(label);
        return (
          <div
            key={id}
            className={`flex items-center justify-between gap-3 ${isChance ? 'flex-wrap gap-y-2' : ''}`}
          >
            <span aria-hidden className="text-soft">
              {name}
            </span>
            <span className="w-36 shrink-0">
              <ValueField
                steppers
                label={name}
                value={value}
                quantity={quantity}
                onChange={(next) => {
                  const { unit } = quantity;
                  if (isLengthUnit(unit)) setLast({ name: command.name, unit });
                  session.adjustLast(adjustable.with(next));
                }}
                tutorialId={`lastOperation.${id}`}
              />
            </span>
            {isChance && (
              <button
                type="button"
                data-tutorial-id={`lastOperation.${id}.another`}
                onClick={() => {
                  attempt(() => {
                    session.adjustLast(adjustable.with(anySeed(value)));
                  });
                }}
                className="button flex basis-full items-center justify-center gap-2"
              >
                <Dices size={18} aria-hidden />
                {t('field.another')}
              </button>
            )}
          </div>
        );
      })}
      {choices.map((adjustable) => (
        <ChoiceRow
          key={adjustable.id}
          choice={adjustable}
          tutorialId={`lastOperation.${adjustable.id}`}
          onChange={(value) => {
            attempt(() => {
              watchLinks(session, () => session.adjustLast(adjustable.with(value)));
            });
          }}
        />
      ))}
    </div>
  );
}
