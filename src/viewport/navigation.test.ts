import { describe, expect, it } from 'vitest';

import { DEFAULT_CAMERA, zoom } from './camera';
import { dragKind, wheelAction } from './navigation';

const wheel = (change: Partial<Parameters<typeof wheelAction>[0]>) => ({
  deltaX: 0,
  deltaY: 0,
  deltaMode: 0,
  ctrlKey: false,
  shiftKey: false,
  ...change,
});

describe('dragKind', () => {
  const press = { altKey: false, shiftKey: false };

  it('navigates with the middle button or Alt + left', () => {
    expect(dragKind({ ...press, button: 1 })).toBe('orbit');
    expect(dragKind({ ...press, button: 1, shiftKey: true })).toBe('pan');
    expect(dragKind({ ...press, button: 0, altKey: true })).toBe('orbit');
    expect(dragKind({ ...press, button: 0, altKey: true, shiftKey: true })).toBe('pan');
  });

  it('leaves plain left and right buttons to other tools', () => {
    expect(dragKind({ ...press, button: 0 })).toBeNull();
    expect(dragKind({ ...press, button: 0, shiftKey: true })).toBeNull();
    expect(dragKind({ ...press, button: 2 })).toBeNull();
    expect(dragKind({ ...press, button: 2, altKey: true })).toBeNull();
  });
});

describe('wheelAction', () => {
  it('zooms with a mouse wheel, forwards is closer', () => {
    expect(wheelAction(wheel({ deltaY: -100 }), 'mouse')).toEqual({ kind: 'zoom', pixels: 30 });
    expect(wheelAction(wheel({ deltaY: 100 }), 'mouse')).toEqual({ kind: 'zoom', pixels: -30 });
  });

  it('still zooms when Shift turns the wheel sideways', () => {
    const event = wheel({ deltaX: -100, shiftKey: true });
    expect(wheelAction(event, 'mouse')).toEqual({ kind: 'zoom', pixels: 30 });
  });

  it('understands wheels that count lines', () => {
    const lines = wheelAction(wheel({ deltaY: -3, deltaMode: 1 }), 'mouse');
    expect(lines).toEqual(wheelAction(wheel({ deltaY: -48 }), 'mouse'));
  });

  it('orbits and pans with two fingers, the model follows them', () => {
    const event = wheel({ deltaX: -8, deltaY: 5 });
    expect(wheelAction(event, 'touchpad')).toEqual({ kind: 'orbit', dx: 8, dy: -5 });
    expect(wheelAction({ ...event, shiftKey: true }, 'touchpad')).toMatchObject({ kind: 'pan' });
  });

  it.each(['mouse', 'touchpad'] as const)('scales exactly with a pinch (%s)', (navigation) => {
    const scale = 1.1;
    const pinch = wheel({ deltaY: -100 * Math.log(scale), ctrlKey: true });
    const action = wheelAction(pinch, navigation);
    if (action.kind !== 'zoom') throw new Error('expected a zoom');
    const { distance } = zoom(DEFAULT_CAMERA, action.pixels);
    expect(DEFAULT_CAMERA.distance / distance).toBeCloseTo(scale, 9);
  });

  it('does not leap when Ctrl is held with a real wheel', () => {
    const action = wheelAction(wheel({ deltaY: -100, ctrlKey: true }), 'mouse');
    if (action.kind !== 'zoom') throw new Error('expected a zoom');
    expect(action.pixels).toBeLessThanOrEqual(40);
  });
});
