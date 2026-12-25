/** The tips that there are. Settings remember them by these names, so they are never renamed. */
export const tipIds = [
  'lost',
  'drag',
  'parts',
  'deleted',
  'shortPull',
  'huge',
  'leftOn',
  'insideOut',
] as const;
export type TipId = (typeof tipIds)[number];
