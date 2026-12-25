import { platform } from './platform';
import { installDiagnostics } from './platform/diagnostics';
import { openGuide } from './tutorial/guide';
import { startInterface } from './ui/start';

// First, so that even a core that fails to load leaves a line in the log.
installDiagnostics(platform);

const root = document.getElementById('root');
if (!root) throw new Error('index.html has no #root');
void startInterface(root, openGuide);
