import { describe, expect, it } from 'vitest';
import type { Change, Command, CoreSession, ElementHit } from '../session';
import { DEFAULT_CAMERA } from './camera';
import { createElementPicker } from './picker';
import { editInfo } from './testing';

const none = { shiftKey: false, ctrlKey: false };
const shift = { shiftKey: true, ctrlKey: false };
const at = { x: 10, y: 10 };
const change: Change = {} as Change;
const face: ElementHit = {
  ...{ elements: { faces: [3] }, place: [1, 2, 3] },
  ...{ selected: false, leads: false },
};

function pickerThatFinds(hit: ElementHit | null, edited = true) {
  const done: Command[] = [];
  const session: Partial<CoreSession> = {
    editInfo: () => (edited ? editInfo() : null),
    elementQuery: () => hit,
    loopQuery: () => hit,
    execute(command) {
      if ('params' in command) done.push(command);
      return change;
    },
  };
  const picker = createElementPicker({
    session: session as CoreSession,
    camera: () => DEFAULT_CAMERA,
    size: { width: 800, height: 600 },
    isThrough: () => false,
  });
  return { picker, done };
}

describe('choosing parts of the edited object', () => {
  it('replaces the selection, or adds to it with Shift', () => {
    const { picker, done } = pickerThatFinds(face);
    picker.click(at, none);
    picker.click(at, shift);
    expect(done).toEqual([
      { name: 'edit.select', params: { elements: { faces: [3] }, how: 'replace' } },
      { name: 'edit.select', params: { elements: { faces: [3] }, how: 'toggle' } },
    ]);
  });

  it('lets go of everything beside the object, but not while adding', () => {
    const { picker, done } = pickerThatFinds(null);
    picker.click(at, shift);
    expect(done).toEqual([]);
    picker.click(at, none);
    expect(done).toEqual([{ name: 'edit.selectBy', params: { by: 'nothing' } }]);
  });

  it('takes a part for dragging and selects it only if it is not selected', () => {
    const fresh = pickerThatFinds(face);
    expect(fresh.picker.take(at)).toEqual([1, 2, 3]);
    expect(fresh.done).toHaveLength(1);
    const chosen = pickerThatFinds({ ...face, selected: true, leads: true });
    expect(chosen.picker.take(at)).toEqual([1, 2, 3]);
    expect(chosen.done).toEqual([]);
    // Only the mirror image is selected: this side takes over and loses none of the others.
    const image = pickerThatFinds({ ...face, selected: true });
    expect(image.picker.take(at)).toEqual([1, 2, 3]);
    expect(image.done).toMatchObject([{ params: { how: 'add' } }]);
    expect(pickerThatFinds(null).picker.take(at)).toBeNull();
  });

  it('takes a whole row at once, also when adding', () => {
    const row = { ...face, elements: { faces: [1, 3, 4] } };
    const fresh = pickerThatFinds(row);
    fresh.picker.loop(at, none);
    // The two clicks before have added the first face and removed it again.
    fresh.picker.loop(at, shift);
    const chosen = pickerThatFinds({ ...row, selected: true });
    chosen.picker.loop(at, shift);
    const how = [...fresh.done, ...chosen.done].map(
      ({ name, params }) => name === 'edit.select' && params.how,
    );
    expect(how).toEqual(['replace', 'add', 'remove']);
  });

  it('does nothing outside of the editing mode', () => {
    const { picker, done } = pickerThatFinds(face, false);
    picker.click(at, none);
    picker.loop(at, none);
    expect(picker.take(at)).toBeNull();
    expect(picker.cut(at)).toBeNull();
    expect(done).toEqual([]);
  });
});
