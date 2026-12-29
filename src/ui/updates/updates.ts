import { platform } from '../../platform';
import { useUi, type UiState } from '../state/store';

/** The start itself comes first, and a program that is opened and closed again needs no news. */
const FIRST_SEARCH = 10_000;
const NEXT_SEARCH = 4 * 60 * 60 * 1000;
/** Until the model is there, and the window that may greet the user. */
const SETTLED = 3000;

/** Looks for a newer version now and then, unless the user wants to do that. */
export function keepUpToDate(): void {
  const look = () => {
    if (isAutomatic()) void searchUpdate(isAutomatic).then(announce);
  };
  void platform.updates.state().then(({ byHand, missed }) => {
    useUi.setState({ updatesByHand: byHand });
    if (!missed) return;
    useUi.setState({ update: { kind: 'missed', ...missed } });
    setTimeout(() => {
      whenCalm((ui) => {
        ui.notify({ kind: 'updateMissed', ...missed });
      });
    }, SETTLED);
  });
  setTimeout(look, FIRST_SEARCH);
  setInterval(look, NEXT_SEARCH);
  useUi.subscribe(({ settings }, { settings: before }) => {
    if (settings.automaticUpdates === before.automaticUpdates) return;
    // One that has been downloaded must not come after the user has said no.
    void platform.updates.plan(settings.automaticUpdates ? 'whenClosed' : 'never');
    if (!settings.automaticUpdates) useUi.setState({ update: null });
  });
}

const isAutomatic = () => useUi.getState().settings.automaticUpdates;

/**
 * What the button in "About" does. Whoever presses it wants the version, whatever the settings
 * say; `isStillWanted` is asked when the download is over, which can be minutes later.
 */
export async function searchUpdate(isStillWanted = () => true): Promise<void> {
  const { update: before } = useUi.getState();
  if (before?.kind === 'searching') return;
  useUi.setState({ update: { kind: 'searching' } });
  const found = await platform.updates.search();
  if (!isStillWanted()) {
    useUi.setState({ update: null });
    return;
  }
  // What was downloaded before is still there when the server cannot be reached now.
  const isLost = found.kind === 'offline' || found.kind === 'failed';
  const update = isLost && before?.kind === 'ready' ? before : found;
  if (update.kind === 'ready') await platform.updates.plan('whenClosed');
  useUi.setState({ update });
}

let announced: string | null = null;

/** Says it once per version, and not into something else. */
function announce(): void {
  const { update } = useUi.getState();
  if (update?.kind !== 'ready' || update.version === announced) return;
  announced = update.version;
  const { version, byHand } = update;
  whenCalm((ui) => {
    ui.notify({ kind: 'updateReady', version, ...(byHand && { byHand }) });
  });
}

function whenCalm(act: (ui: UiState) => void): void {
  const isCalm = ({ dialog, dragging, notice, unsavedQuestion, fatal, jobs }: UiState) =>
    !(dialog ?? dragging ?? notice ?? unsavedQuestion ?? fatal) && jobs.length === 0;
  const ui = useUi.getState();
  if (isCalm(ui)) {
    act(ui);
    return;
  }
  const stop = useUi.subscribe((state) => {
    if (!isCalm(state)) return;
    stop();
    act(state);
  });
}
