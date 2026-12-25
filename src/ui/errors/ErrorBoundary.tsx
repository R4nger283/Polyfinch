import { Component, type ReactNode } from 'react';
import { classifyProblem, type FatalProblem } from './classify';
import { useUi } from '../state/store';
import { ErrorScreen } from './ErrorScreen';

interface State {
  problem: FatalProblem | null;
}

/** Does not log: React prints what it catches to the console, which diagnostics sends to the log. */
export class ErrorBoundary extends Component<{ children: ReactNode }, State> {
  override state: State = { problem: null };

  static getDerivedStateFromError(error: unknown): State {
    return { problem: classifyProblem(error) };
  }

  /** The rest of the program has to know as well, for instance when the window is closed. */
  override componentDidCatch(error: unknown) {
    useUi.getState().fail(classifyProblem(error));
  }

  override render() {
    return this.state.problem ? <ErrorScreen problem={this.state.problem} /> : this.props.children;
  }
}
