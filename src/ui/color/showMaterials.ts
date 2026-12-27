import { useUi } from '../state/store';

/**
 * In the solid view gold looks like yellow paint. Whoever chooses a material wants to see it, so
 * the view changes; the answer brings the old one back, for somebody who thinks better of it.
 */
export function showMaterials(): () => void {
  const { shading, changeView } = useUi.getState();
  // The other two are for looking through things, which somebody wants to do right now.
  if (shading !== 'solid') return () => undefined;
  changeView({ shading: 'material' });
  return () => {
    changeView({ shading });
  };
}
