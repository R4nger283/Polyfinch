import { useEffect, useState } from 'react';
import { readKeyLabels, type KeyLabels } from './shortcuts';

const unknown: KeyLabels = new Map();
let reading: Promise<KeyLabels> | undefined;

/** What the user's keyboard has printed on its keys; asked for once per window. */
export function useKeyLabels(): KeyLabels {
  const [labels, setLabels] = useState(unknown);
  useEffect(() => {
    let mounted = true;
    reading ??= readKeyLabels();
    void reading.then((read) => {
      if (mounted) setLabels(read);
    });
    return () => {
      mounted = false;
    };
  }, []);
  return labels;
}
