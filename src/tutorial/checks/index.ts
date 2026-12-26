/**
 * Everything a condition can ask. To add a check: write it in one of the files here, add its name
 * to `lessons/schema.json`, and a test to `checks.test.ts`.
 *
 * The imports have their ending so that Node can run these files directly. It only strips types: `import type` for types, no enums, no imports of the app.
 */
import { cameraChecks } from './camera.ts';
import type { Check } from './check.ts';
import { editChecks } from './edit.ts';
import { printChecks } from './print.ts';
import { sceneChecks } from './scene.ts';

/** By the `type` of the condition that uses them. */
export const checks: Record<'scene' | 'ui', Record<string, Check>> = {
  scene: { ...sceneChecks, ...editChecks },
  ui: { ...cameraChecks, ...printChecks },
};

export { operators, passes } from './compare.ts';
export type { Check, CheckContext } from './check.ts';
