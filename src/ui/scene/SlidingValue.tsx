import { useRef } from 'react';
import type { Command, CoreSession } from '../../session';
import { Slider } from '../components/Slider';
import { ValueField } from '../components/ValueField';
import type { Quantity } from '../i18n/numbers';
import { attempt } from '../tools/runTool';

interface SlidingValueProps {
  session: CoreSession;
  label: string;
  value: number;
  quantity: Quantity;
  /** Without one there is only the field. */
  range?: { min: number; max: number; step: number } | undefined;
  tutorialId: string;
  /** What gives the model this value. */
  set: (value: number) => Command;
}

/** A number that can be typed, and below it a slider that shows every place on the way. */
export function SlidingValue(props: SlidingValueProps) {
  const { session, label, value, quantity, range, tutorialId, set } = props;
  /** What it was when the handle was taken; null between two movements. */
  const before = useRef<number | null>(null);
  return (
    <div className="flex flex-col gap-1">
      <div className="flex items-center justify-between gap-3">
        <span aria-hidden className="text-soft">
          {label}
        </span>
        <span className="w-36 shrink-0">
          <ValueField
            steppers
            {...{ label, value, quantity, tutorialId }}
            onChange={(next) => {
              session.execute(set(next));
            }}
          />
        </span>
      </div>
      {range && (
        <Slider
          {...{ label, value, range }}
          text={`${quantity.format(value)} ${quantity.unit}`}
          tutorialId={`${tutorialId}.slider`}
          onSlide={(next) => {
            before.current ??= value;
            attempt(() => {
              // Back where it was there is nothing to do.
              if (next === before.current) session.cancel();
              else session.preview(set(next));
            });
          }}
          onSettle={() => {
            before.current = null;
            attempt(() => {
              session.commit();
            });
          }}
          onCancel={() => {
            before.current = null;
            attempt(() => {
              session.cancel();
            });
          }}
        />
      )}
    </div>
  );
}
