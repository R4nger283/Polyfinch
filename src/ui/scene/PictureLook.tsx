import { useId, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import type { CommandParams, CoreSession, ImageLook, ObjectId } from '../../session';
import { Segments } from '../components/Choices';
import { ValueField } from '../components/ValueField';
import { percent } from '../i18n/numbers';
import { useUi } from '../state/store';
import type { ToolContext } from '../tools/registry';
import { attempt } from '../tools/runTool';
import { ToolGroup } from '../tools/ToolGroup';

interface PictureLookProps {
  session: CoreSession;
  context: ToolContext | null;
  object: ObjectId;
  look: ImageLook;
}

/** How a reference picture is shown; it has this instead of a surface and a center point. */
export function PictureLook({ session, context, object, look }: PictureLookProps) {
  const { t } = useTranslation();
  const language = useUi((state) => state.settings.language);
  const depthLabel = useId();
  function change(next: Omit<CommandParams<'image.setLook'>, 'objects'>) {
    attempt(() => {
      session.execute({ name: 'image.setLook', params: { objects: [object], ...next } });
    });
  }
  return (
    <section aria-label={t('picture.look')} className="flex flex-col gap-2">
      <h4 aria-hidden className="text-small font-semibold text-soft">
        {t('picture.look')}
      </h4>
      <div className="flex items-center justify-between gap-3">
        <span aria-hidden className="text-soft">
          {t('field.opacity')}
        </span>
        <span className="w-36 shrink-0">
          <ValueField
            steppers
            label={t('field.opacity')}
            value={look.opacity}
            quantity={percent(language)}
            onChange={(opacity) => {
              change({ opacity: Math.min(Math.max(opacity, 0), 1) });
            }}
            tutorialId="picture.opacity"
          />
        </span>
      </div>
      <div
        role="radiogroup"
        aria-labelledby={depthLabel}
        className="flex flex-col items-start gap-1"
      >
        <span id={depthLabel} className="text-soft">
          {t('picture.depth.label')}
        </span>
        <Segments
          tutorialId="picture.depth"
          value={look.depth}
          choices={(['behind', 'scene', 'front'] as const).map((value) => ({
            value,
            text: t(`picture.depth.${value}`),
          }))}
          onChange={(depth) => {
            change({ depth });
          }}
        />
      </div>
      <Check
        tutorialId="picture.mirrored"
        checked={look.mirrored}
        onChange={(mirrored) => {
          change({ mirrored });
        }}
      >
        {t('picture.mirrored')}
      </Check>
      <Check
        tutorialId="picture.locked"
        checked={look.locked}
        onChange={(locked) => {
          change({ locked });
        }}
      >
        {t('picture.locked')}
      </Check>
      <p className="text-small text-soft">{t('picture.lockedNote')}</p>
      <ToolGroup title={null} group="card" context={context} />
    </section>
  );
}

interface CheckProps {
  tutorialId: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
  children: ReactNode;
}

function Check({ tutorialId, checked, onChange, children }: CheckProps) {
  return (
    <label className="flex min-h-8 cursor-pointer items-center gap-2">
      <input
        type="checkbox"
        checked={checked}
        data-tutorial-id={tutorialId}
        onChange={({ target }) => {
          onChange(target.checked);
        }}
        className="size-4 cursor-pointer accent-accent"
      />
      {children}
    </label>
  );
}
