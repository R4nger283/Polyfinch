/** Three.js layers: which parts of the scene a drawing pass takes. */
export const SURFACE_LAYER = 0;
/** Selected objects are here in addition to the surface layer. */
export const SELECTED_LAYER = 1;
export const EDGE_LAYER = 2;
export const GRID_LAYER = 3;
/** Reference pictures: under everything, among the objects, and over everything. */
export const BEHIND_LAYER = 4;
export const PICTURE_LAYER = 5;
export const FRONT_LAYER = 6;
/** What effects make of the object that is being edited; the object itself is on the surface layer. */
export const RESULT_LAYER = 7;
/**
 * Where effects give the edited object another shape, this one is solid, and the object itself is
 * the cage around it: it has no colour, but hides those of its own lines that lie behind it.
 */
export const RESHAPED_LAYER = 8;
export const CAGE_LAYER = 9;
/** Has a material that one sees through; on the surface layer as well. */
export const GLASS_LAYER = 10;
