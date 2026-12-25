import { Hand, Mouse, Rotate3d, Touchpad, ZoomIn } from 'lucide-react';
import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { gridSpacing, type Viewport } from '../../viewport';
import { ChoiceSwitch } from '../components/ChoiceSwitch';
import { useUi } from '../state/store';
import { tools, type ToolContext } from '../tools/registry';
import { ToolButton } from '../tools/ToolButton';
import { DragButton } from './DragButton';
import { ViewCube } from './ViewCube';

interface ViewControlsProps {
  viewport: Viewport;
  context: ToolContext | null;
}

/** Everything that floats over the 3D view and moves the camera. */
export function ViewControls({ viewport, context }: ViewControlsProps) {
  const { t } = useTranslation();
  const { navigation } = useUi((state) => state.settings);
  const changeSettings = useUi((state) => state.changeSettings);
  return (
    <>
      <div className="absolute top-3 right-3 flex flex-col items-stretch gap-2">
        <ViewCube viewport={viewport} />
        <div role="group" aria-label={t('nav.label')} className="overlay flex flex-col">
          <DragButton
            tutorialId="nav.orbit"
            nameKey="nav.orbit.name"
            descriptionKey="nav.orbit.description"
            icon={<Rotate3d size={18} aria-hidden />}
            onDrag={(dx, dy) => {
              viewport.orbitBy(dx, dy);
            }}
          />
          <DragButton
            tutorialId="nav.pan"
            nameKey="nav.pan.name"
            descriptionKey="nav.pan.description"
            icon={<Hand size={18} aria-hidden />}
            onDrag={(dx, dy) => {
              viewport.panBy(dx, dy);
            }}
          />
          <DragButton
            tutorialId="nav.zoom"
            nameKey="nav.zoom.name"
            descriptionKey="nav.zoom.description"
            icon={<ZoomIn size={18} aria-hidden />}
            onDrag={(dx, dy) => {
              viewport.zoomBy(dx - dy);
            }}
          />
          {tools
            .filter((tool) => tool.group === 'camera')
            .map((tool) => (
              <ToolButton
                key={tool.id}
                {...{ tool, context }}
                iconSize={18}
                side="left"
                className="overlay-button"
              />
            ))}
        </div>
      </div>
      <GridScale viewport={viewport} />
      <div className="overlay absolute bottom-3 left-3 flex items-center gap-2 pl-3 text-small">
        <span aria-hidden>{t('nav.device.title')}</span>
        <ChoiceSwitch
          tutorialId="nav.device"
          label={t('nav.device.label')}
          description={t('nav.device.description')}
          off={{ label: t('nav.device.mouse'), icon: <Mouse size={16} aria-hidden /> }}
          on={{ label: t('nav.device.touchpad'), icon: <Touchpad size={16} aria-hidden /> }}
          checked={navigation === 'touchpad'}
          onChange={(checked) => {
            changeSettings({ navigation: checked ? 'touchpad' : 'mouse' });
          }}
          hintSide="top"
        />
      </div>
    </>
  );
}

/** How long a square of the grid is; it changes while zooming. */
function GridScale({ viewport }: { viewport: Viewport }) {
  const { t } = useTranslation();
  const [spacing, setSpacing] = useState(1);
  // The text contains a length, so it changes with the unit.
  useUi((state) => state.settings.lengthUnit);
  const isShown = useUi((state) => state.settings.showGrid);
  useEffect(
    () =>
      viewport.subscribeCamera((camera) => {
        setSpacing(gridSpacing(camera).spacing);
      }),
    [viewport],
  );
  if (!isShown) return null;
  return (
    <p
      data-tutorial-id="viewport.gridScale"
      className="pointer-events-none absolute right-4 bottom-3 text-small text-soft"
    >
      {t('viewport.gridScale', { spacing })}
    </p>
  );
}
