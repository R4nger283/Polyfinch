import { Color, LinearSRGBColorSpace } from 'three';

/** CSS custom properties that colour the view, with the values used when one is not defined. */
const THEME_VARIABLES = {
  background: ['--viewport-bg', '#24262b'],
  grid: ['--viewport-grid', '#3a3d45'],
  gridMajor: ['--viewport-grid-major', '#565b66'],
  /** What a 3D printer prints on. */
  plate: ['--viewport-plate', '#8fdcb8'],
  axisX: ['--viewport-axis-x', '#d8504d'],
  axisY: ['--viewport-axis-y', '#63a63a'],
  axisZ: ['--viewport-axis-z', '#4f86d9'],
  surface: ['--viewport-surface', '#c9cdd6'],
  backface: ['--viewport-backface', '#b5309b'],
  edge: ['--viewport-edge', '#e3e6ec'],
  /** Edges and points on the surface of the object that is being edited. */
  meshLine: ['--viewport-mesh-line', '#2f4039'],
  /** The same around an object that effects have reshaped: seen on it and beside it. */
  cage: ['--viewport-cage', '#6b9083'],
  /** Edges that are marked as sharp. */
  sharp: ['--viewport-sharp', '#8a5cf0'],
  /** Edges at which the surface is cut open for a picture. */
  seam: ['--viewport-seam', '#12c4c4'],
  selection: ['--viewport-selection', '#ff9d42'],
  handle: ['--viewport-handle', '#a9b4c0'],
  /** Where the front of a face looks. */
  direction: ['--viewport-direction', '#9a6bff'],
  highlight: ['--viewport-highlight', '#ffffff'],
  guide: ['--guide', '#62aeff'],
  /** Places that are pointed out, for example because they cannot be printed. */
  mark: ['--viewport-mark', '#ff4757'],
} as const;

export type ViewportTheme = Record<keyof typeof THEME_VARIABLES, Color>;

/**
 * The colours keep their sRGB numbers: our shaders write them to the screen as they are, so a
 * theme colour looks exactly like the same colour in the interface.
 */
export function readTheme(element: Element): ViewportTheme {
  const style = getComputedStyle(element);
  const read = ([variable, fallback]: readonly [string, string]) => {
    const color = new Color().setStyle(fallback, LinearSRGBColorSpace);
    const value = style.getPropertyValue(variable).trim();
    return value ? color.setStyle(value, LinearSRGBColorSpace) : color;
  };
  return {
    background: read(THEME_VARIABLES.background),
    grid: read(THEME_VARIABLES.grid),
    gridMajor: read(THEME_VARIABLES.gridMajor),
    plate: read(THEME_VARIABLES.plate),
    axisX: read(THEME_VARIABLES.axisX),
    axisY: read(THEME_VARIABLES.axisY),
    axisZ: read(THEME_VARIABLES.axisZ),
    surface: read(THEME_VARIABLES.surface),
    backface: read(THEME_VARIABLES.backface),
    edge: read(THEME_VARIABLES.edge),
    meshLine: read(THEME_VARIABLES.meshLine),
    cage: read(THEME_VARIABLES.cage),
    sharp: read(THEME_VARIABLES.sharp),
    seam: read(THEME_VARIABLES.seam),
    selection: read(THEME_VARIABLES.selection),
    handle: read(THEME_VARIABLES.handle),
    direction: read(THEME_VARIABLES.direction),
    highlight: read(THEME_VARIABLES.highlight),
    guide: read(THEME_VARIABLES.guide),
    mark: read(THEME_VARIABLES.mark),
  };
}
