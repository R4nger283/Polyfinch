import { Pin } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { CoreError, type Command, type CoreSession } from '../../session';
import type { AlignHandles as Handles, Viewport } from '../../viewport';
import { isCoreCrash } from '../errors/classify';
import { reportFatal } from '../errors/report';
import { Hint } from '../components/Hint';
import * as icons from '../icons';
import { attempt } from '../tools/runTool';
import { Lines } from './LineParts';

type Align = Extract<Command, { name: 'object.align' }>;

const axes = ['x', 'y', 'z'] as const;
const ends = ['min', 'center', 'max'] as const;

/**
 * Beside what is selected, a line for each direction with three places on it: where the objects
 * come together. What it would look like is shown while the pointer rests there.
 */
export function AlignHandles({ session, viewport }: { session: CoreSession; viewport: Viewport }) {
  const { t } = useTranslation();
  const [handles, setHandles] = useState<Handles | null>(null);
  const shown = useRef<string | null>(null);
  useEffect(() => viewport.subscribeAlign(setHandles), [viewport]);

  const stop = () => {
    if (shown.current === null) return;
    shown.current = null;
    session.cancel();
  };
  const latest = useRef(stop);
  useEffect(() => {
    latest.current = stop;
  });
  const isThere = handles !== null;
  useEffect(() => {
    if (!isThere) return;
    const end = () => {
      latest.current();
    };
    // Before all shortcuts: Undo, for example, means the model as it was. The click or the key
    // that the handle itself takes begins anew.
    const options = { capture: true };
    window.addEventListener('keydown', end, options);
    window.addEventListener('pointerdown', end, options);
    window.addEventListener('blur', end);
    return () => {
      window.removeEventListener('keydown', end, options);
      window.removeEventListener('pointerdown', end, options);
      window.removeEventListener('blur', end);
      end();
    };
  }, [isThere]);
  if (!handles) return null;

  const { rows, objects, anchor, top } = handles;
  const commandFor = (axis: Align['params']['axis'], to: Align['params']['to']): Align => ({
    name: 'object.align',
    params: { objects: [...objects], axis, to, ...(anchor !== null && { anchor }) },
  });
  const show = (id: string, command: Align) => {
    if (shown.current === id) return;
    try {
      session.preview(command);
      shown.current = id;
    } catch (error) {
      // What cannot be done is said when it is asked for, not while the pointer passes by.
      if (!(error instanceof CoreError) || isCoreCrash(error)) reportFatal(error);
    }
  };
  return (
    <>
      <Lines className="align-lines">
        {rows.map(({ axis, places: [from, , to] }) => {
          const line = { x1: from.x, y1: from.y, x2: to.x, y2: to.y };
          return (
            <g key={axis}>
              <line {...line} className="rim" />
              <line {...line} data-axis={axes[axis]} />
            </g>
          );
        })}
      </Lines>
      <div role="group" aria-label={t('align.title')}>
        {rows.map(({ axis: index, places }) =>
          ends.map((to, place) => {
            const axis = axes[index];
            const at = places[place];
            const id = `${axis}.${to}`;
            const command = commandFor(axis, to);
            return (
              at && (
                <Hint
                  key={id}
                  title={t(`align.${axis}.${to}`)}
                  side={axis === 'z' ? 'left' : 'bottom'}
                >
                  <button
                    type="button"
                    aria-label={t(`align.${axis}.${to}`)}
                    data-tutorial-id={`align.handle.${id}`}
                    data-axis={axis}
                    style={{ left: at.x, top: at.y }}
                    // Not when it only slides under the pointer, as after a click on another one.
                    onPointerMove={({ movementX, movementY, buttons }) => {
                      if (buttons === 0 && (movementX !== 0 || movementY !== 0)) show(id, command);
                    }}
                    onPointerLeave={stop}
                    onFocus={({ currentTarget }) => {
                      if (currentTarget.matches(':focus-visible')) show(id, command);
                    }}
                    onBlur={stop}
                    onClick={() => {
                      stop();
                      attempt(() => {
                        session.execute(command);
                      });
                    }}
                    className="align-handle"
                  >
                    <icons.AlignIcon axis={axis} to={to} size={18} aria-hidden />
                  </button>
                </Hint>
              )
            );
          }),
        )}
      </div>
      {anchor !== null && top && (
        <output
          data-tutorial-id="align.anchor"
          className="align-anchor"
          style={{ left: top.x, top: top.y }}
        >
          <Pin size={14} aria-hidden />
          {t('align.anchor')}
        </output>
      )}
    </>
  );
}
