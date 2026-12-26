import { useTranslation } from 'react-i18next';
import type { CoreSession } from '../../session';
import { Segments } from '../components/Choices';
import { Hint } from '../components/Hint';
import type { TextKey } from '../i18n';
import { useSessionValue } from '../scene/useSessionValue';
import { useUi } from '../state/store';
import { useActiveTool, useEditing } from '../tools/useEditing';
import { aroundOffer, axesOffer } from './frameOffers';

const countMoved = (session: CoreSession) =>
  session.objects().filter((it) => it.selected && it.visible).length;

/** Around what and along which axes the current tool works; only in Advanced mode. */
export function FrameChoices({ session }: { session: CoreSession }) {
  const { t } = useTranslation();
  const settings = useUi((state) => state.settings);
  const { changeSettings, notify } = useUi.getState();
  const tool = useActiveTool(session);
  const isEditing = useEditing(session) !== null;
  const count = useSessionValue(session, countMoved);
  if (settings.level === 'basic') return null;
  if (tool !== 'move' && tool !== 'rotate' && tool !== 'resize') return null;

  const around = aroundOffer(tool, settings, { count, isEditing });
  const axes = axesOffer(tool, settings, isEditing);
  const isLimited = axes.choices.some(({ idle }) => idle);
  return (
    <div className="overlay pointer-events-auto flex flex-wrap items-center gap-x-3 gap-y-1">
      {around && tool !== 'move' && (
        <Group
          tutorialId="frame.around"
          label={`frame.${tool}`}
          description={isEditing ? 'frame.partsDescription' : `frame.${tool}Description`}
          blender="Pivot Point"
        >
          <Segments
            tutorialId="frame.around"
            value={around.value}
            choices={around.choices.map((it) => ({ ...it, text: t(it.text) }))}
            onChange={(value) => {
              changeSettings(around.change(value));
            }}
          />
        </Group>
      )}
      <Group
        tutorialId="frame.axes"
        label="frame.axes"
        description={isLimited ? 'notice.onlyObjectAxes' : 'frame.axesDescription'}
        blender="Transform Orientation"
      >
        <Segments
          tutorialId="frame.axes"
          value={axes.value}
          choices={axes.choices.map((it) => ({ ...it, text: t(it.text) }))}
          onChange={(value) => {
            if (axes.choices.some((it) => it.value === value && it.idle)) {
              notify({ kind: 'onlyObjectAxes' });
            } else changeSettings(axes.change(value));
          }}
        />
      </Group>
    </div>
  );
}

interface GroupProps {
  tutorialId: string;
  label: TextKey;
  description: TextKey;
  blender: string;
  children: React.ReactNode;
}

function Group({ tutorialId, label, description, blender, children }: GroupProps) {
  const { t } = useTranslation();
  const name = t(label);
  return (
    <Hint title={`${name} (${blender})`} description={t(description)}>
      <div
        role="radiogroup"
        aria-label={name}
        data-tutorial-id={tutorialId}
        className="flex items-center gap-2 pl-2"
      >
        <span aria-hidden className="text-small font-medium whitespace-nowrap">
          {name}
        </span>
        {children}
      </div>
    </Hint>
  );
}
