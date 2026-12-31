import type { ReactNode, SVGProps } from 'react';

/** Our own tool icons: a 24 px grid, one line width, drawn from the same angle as the 3D view. */
export interface IconProps extends Omit<SVGProps<SVGSVGElement>, 'children'> {
  size?: number;
}

function icon(name: string, drawing: ReactNode) {
  function Icon({ size = 24, ...rest }: IconProps) {
    return (
      <svg
        width={size}
        height={size}
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth={1.75}
        strokeLinecap="round"
        strokeLinejoin="round"
        {...rest}
      >
        {drawing}
      </svg>
    );
  }
  Icon.displayName = name;
  return Icon;
}

export const CubeIcon = icon(
  'CubeIcon',
  <path d="M12 3l8 4v10l-8 4-8-4V7zM4 7l8 4 8-4M12 11v10" />,
);
export const SphereIcon = icon(
  'SphereIcon',
  <>
    <circle cx="12" cy="12" r="9" />
    <path d="M3 12c0 2 4 3.5 9 3.5s9-1.5 9-3.5" />
  </>,
);
export const IcosphereIcon = icon(
  'IcosphereIcon',
  <path d="M12 3l8 4.5v9L12 21l-8-4.5v-9zM12 7.5l4.5 7.5h-9zM12 3v4.5M4 7.5l8 0 8 0M4 16.5l3.5-1.5M20 16.5l-3.5-1.5M7.5 15l4.5 6 4.5-6" />,
);
export const CylinderIcon = icon(
  'CylinderIcon',
  <>
    <ellipse cx="12" cy="6" rx="7" ry="3" />
    <path d="M5 6v12c0 1.7 3.1 3 7 3s7-1.3 7-3V6" />
  </>,
);
export const ConeIcon = icon(
  'ConeIcon',
  <path d="M12 3L5 18c0 1.7 3.1 3 7 3s7-1.3 7-3zM5 18c0-1.7 3.1-3 7-3s7 1.3 7 3" />,
);
export const PlaneIcon = icon('PlaneIcon', <path d="M12 6l9 5.5-9 5.5-9-5.5z" />);
export const TorusIcon = icon(
  'TorusIcon',
  <>
    <ellipse cx="12" cy="12" rx="9" ry="6" />
    <path d="M8 11.5c.8 1.3 2.3 2 4 2s3.2-.7 4-2M9 12.7c.7-.8 1.7-1.2 3-1.2s2.3.4 3 1.2" />
  </>,
);
export const GearIcon = icon(
  'GearIcon',
  <>
    <path d="M10.4 5.6l.2-2.8h2.8l.2 2.8 1.8.8 2.1-1.9 2 2-1.9 2.1.8 1.8 2.8.2v2.8l-2.8.2-.8 1.8 1.9 2.1-2 2-2.1-1.9-1.8.8-.2 2.8h-2.8l-.2-2.8-1.8-.8-2.1 1.9-2-2 1.9-2.1-.8-1.8-2.8-.2v-2.8l2.8-.2.8-1.8-1.9-2.1 2-2 2.1 1.9z" />
    <circle cx="12" cy="12" r="2.5" />
  </>,
);
/** Standing on its head, as it is added. */
export const ScrewIcon = icon(
  'ScrewIcon',
  <path d="M4.5 16.5h15V21h-15zM9.5 16.5V21M14.5 16.5V21M8.5 16.5V5L10 3h4l1.5 2v11.5M8.5 8.5l7-2.5M8.5 12l7-2.5M8.5 15.5l7-2.5" />,
);
export const NutIcon = icon(
  'NutIcon',
  <>
    <path d="M3 9.5L7.5 5h9L21 9.5 16.5 14h-9zM3 9.5v5L7.5 19h9l4.5-4.5v-5M7.5 14v5M16.5 14v5" />
    <ellipse cx="12" cy="9.5" rx="4" ry="2.3" />
  </>,
);
/** What a 3D printer prints on, with something small on it. */
export const PlateIcon = icon(
  'PlateIcon',
  <path d="M2.5 16.5L12 21.5l9.5-5L12 11.5zM12 4l4 2v5l-4 2-4-2V6zM8 6l4 2 4-2M12 8v5" />,
);
/** A nozzle above the layers that it has laid down. */
export const PrintCheckIcon = icon(
  'PrintCheckIcon',
  <path d="M7 3h10v4.5L13.5 11h-3L7 7.5zM12 11v2.5M7.5 13.5h9M5.5 17h13M3.5 20.5h17" />,
);
export const SelectIcon = icon('SelectIcon', <path d="M6 3l13 9-6 1.2L9.8 19z" />);
export const LassoSelectIcon = icon(
  'LassoSelectIcon',
  <>
    <path
      d="M7.5 15.5C4.8 14.4 3 12.3 3 10c0-3.6 4-6.5 9-6.5s9 2.9 9 6.5c0 1.4-.6 2.7-1.7 3.8"
      strokeDasharray="3.2 2.6"
    />
    <path d="M11 11l9 5.2-4.1.9-2.3 3.6z" />
  </>,
);
export const BrushSelectIcon = icon(
  'BrushSelectIcon',
  <>
    <circle cx="10" cy="10" r="7" strokeDasharray="3.2 2.3" />
    <path d="M11 11l9 5.2-4.1.9-2.3 3.6z" />
  </>,
);
export const MoveIcon = icon(
  'MoveIcon',
  <path d="M12 3v18M3 12h18M9.5 5.5L12 3l2.5 2.5M9.5 18.5L12 21l2.5-2.5M5.5 9.5L3 12l2.5 2.5M18.5 9.5L21 12l-2.5 2.5" />,
);
export const RotateIcon = icon('RotateIcon', <path d="M19.5 9A8 8 0 1 0 20 13M20 4v5h-5" />);
export const ResizeIcon = icon(
  'ResizeIcon',
  <>
    <rect x="3" y="12" width="9" height="9" rx="1" />
    <path d="M14 10l7-7M15.5 3H21v5.5M8 8V4h3M20 13v7h-4" />
  </>,
);
export const SnapIcon = icon(
  'SnapIcon',
  <path d="M5 3v9a7 7 0 0 0 14 0V3h-4.5v9a2.5 2.5 0 0 1-5 0V3zM5 7.5h4.5M14.5 7.5H19" />,
);
export const SoftIcon = icon(
  'SoftIcon',
  <path d="M2 19c5 0 6-13 10-13s5 13 10 13M12 17v-6.5M9.8 12.7L12 10.5l2.2 2.2" />,
);
export const MirrorIcon = icon(
  'MirrorIcon',
  <path d="M12 3v2M12 8v2M12 13v2M12 18v3M9 6v12H3zM15 6v12h6z" />,
);
export const RowIcon = icon(
  'RowIcon',
  <>
    <rect x="2.5" y="9" width="5" height="6" rx="1" fill="currentColor" />
    <path d="M10.5 9h3a1 1 0 0 1 1 1v4a1 1 0 0 1-1 1h-3a1 1 0 0 1-1-1v-4a1 1 0 0 1 1-1zM17.5 9h3a1 1 0 0 1 1 1v4a1 1 0 0 1-1 1h-3a1 1 0 0 1-1-1v-4a1 1 0 0 1 1-1z" />
  </>,
);
export const CircleOfCopiesIcon = icon(
  'CircleOfCopiesIcon',
  <>
    <circle cx="12" cy="4.5" r="2.2" fill="currentColor" />
    <circle cx="18.5" cy="8.25" r="2.2" />
    <circle cx="18.5" cy="15.75" r="2.2" />
    <circle cx="12" cy="19.5" r="2.2" />
    <circle cx="5.5" cy="15.75" r="2.2" />
    <circle cx="5.5" cy="8.25" r="2.2" />
  </>,
);
/** A thick letter T, seen a little from above. */
export const TextIcon = icon(
  'TextIcon',
  <>
    <path d="M3 7.5h12.5V11h-4.25v9h-4v-9H3z" />
    <path d="M3 7.5L6.5 4H19l-3.5 3.5M19 4v3.5L15.5 11M11.25 20l3.5-3.5v-5" />
  </>,
);
/** A line that has come almost all the way round, and the pencil that draws it. */
export const SketchIcon = icon(
  'SketchIcon',
  <>
    <path d="M9.5 20H4V8l6-4 7 3.5" />
    <path d="M18.5 9l3 3-7.5 7.5-4 1 1-4z" fill="currentColor" fillOpacity={0.35} />
  </>,
);
/** A plate with a hole in it. */
export const HoleIcon = icon(
  'HoleIcon',
  <>
    <path d="M3 9l9-5 9 5v6l-9 5-9-5zM3 9l9 5 9-5M12 14v6" />
    <ellipse cx="12" cy="9" rx="3.6" ry="2" fill="currentColor" />
  </>,
);
export const CombineIcon = icon(
  'CombineIcon',
  <>
    <path d="M14.5 9V3.5h-11v11H9" />
    <circle cx="15" cy="15" r="6" />
    <path d="M14.5 9v5.5H9A6 6 0 0 1 14.5 9z" fill="currentColor" />
  </>,
);
export const SmoothSurfaceIcon = icon(
  'SmoothSurfaceIcon',
  <>
    <path d="M3.5 3.5h17v17h-17z" strokeDasharray="2.6 2.6" />
    <circle cx="12" cy="12" r="6.5" />
  </>,
);
export const ThickenIcon = icon(
  'ThickenIcon',
  <>
    <path d="M3 5h4.5v10a1.5 1.5 0 0 0 1.5 1.5h6a1.5 1.5 0 0 0 1.5-1.5V5H21v11a5 5 0 0 1-5 5H8a5 5 0 0 1-5-5z" />
  </>,
);
export const BendIcon = icon(
  'BendIcon',
  <path d="M4 21v-7A10 10 0 0 1 14 4h7v6h-7a4 4 0 0 0-4 4v7z" />,
);
export const TwistIcon = icon(
  'TwistIcon',
  <path d="M6 3h12M6 21h12M6 3c0 7 12 11 12 18M18 3c0 7-12 11-12 18" />,
);
export const TaperIcon = icon(
  'TaperIcon',
  <>
    <path d="M9.5 4h5L20 20H4z" />
    <path d="M4 14V4h2M20 14V4h-2" strokeOpacity={0.5} strokeDasharray="2 2.5" />
  </>,
);
export const SymmetrizeIcon = icon(
  'SymmetrizeIcon',
  <>
    <path d="M12 3v18" strokeDasharray="2 3" />
    <path d="M9 6v12H3z" fill="currentColor" />
    <path d="M15 6v12h6z" strokeDasharray="2.5 2.5" />
  </>,
);
export const AlignToolIcon = icon('AlignToolIcon', <path d="M4 3v18M7 7h13v3H7zM7 14h8v3H7z" />);
/** A block with something on its side. */
export const PlaceToolIcon = icon(
  'PlaceToolIcon',
  <>
    <path d="M3 7.5L11 4l8 3.5v9L11 20l-8-3.5zM3 7.5L11 11l8-3.5M11 11v9" />
    <path d="M13.5 13l3-1.3v3.4l-3 1.3z" fill="currentColor" />
  </>,
);
export const DropToGroundIcon = icon(
  'DropToGroundIcon',
  <path d="M8 3h8v6H8zM12 11v6M9.5 14.5L12 17l2.5-2.5M4 21h16" />,
);
export const MeasureIcon = icon(
  'MeasureIcon',
  <path d="M3 16L16 3l5 5L8 21zM7 12l2 2M10 9l3 3M13 6l2 2" />,
);
interface AlignIconProps extends IconProps {
  axis: 'x' | 'y' | 'z';
  to: 'min' | 'center' | 'max';
}

/** Two bars at a line. Drawn for left and right; the other directions are turned. */
export function AlignIcon({ axis, to, ...rest }: AlignIconProps) {
  const line = { min: 4, center: 12, max: 20 }[to];
  const bar = (length: number, y: number) => {
    const x = { min: line + 2.5, center: line - length / 2, max: line - 2.5 - length }[to];
    return <rect x={x} y={y} width={length} height={4} rx={1} fill="currentColor" />;
  };
  return (
    <AxisDrawing {...{ axis }} {...rest}>
      <path d={`M${String(line)} 3v18`} />
      {bar(13, 6)}
      {bar(8, 14)}
    </AxisDrawing>
  );
}

export function DistributeIcon({ axis, ...rest }: Omit<AlignIconProps, 'to'>) {
  return (
    <AxisDrawing {...{ axis }} {...rest}>
      <path d="M3 4v16M21 4v16" />
      <rect x={9.5} y={7} width={5} height={10} rx={1} fill="currentColor" />
    </AxisDrawing>
  );
}

/** Up is where the highest coordinate is: top for Z, the back for Y. */
function AxisDrawing({
  axis,
  size = 24,
  children,
  ...rest
}: Omit<AlignIconProps, 'to'> & { children: ReactNode }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.75}
      strokeLinecap="round"
      {...rest}
    >
      <g transform={axis === 'x' ? undefined : 'rotate(-90 12 12)'}>{children}</g>
    </svg>
  );
}

export const WireframeIcon = icon(
  'WireframeIcon',
  <path d="M12 3l8 4v10l-8 4-8-4V7zM4 7l8 4 8-4M12 11v10M4 17l8-4 8 4M12 3v10" />,
);
export const XrayIcon = icon(
  'XrayIcon',
  <>
    <path d="M12 3l8 4v10l-8 4-8-4V7zM4 7l8 4 8-4M12 11v10" />
    <path d="M4 17l8-4 8 4M12 3v10" strokeDasharray="1.5 3" />
  </>,
);
/** A ball with a light on it. */
export const MaterialIcon = icon(
  'MaterialIcon',
  <>
    <circle cx="12" cy="12" r="9" />
    <path d="M7 11a5 5 0 0 1 4-4M16.5 15.5a6 6 0 0 1-3 2" />
  </>,
);
export const ViewSettingsIcon = icon(
  'ViewSettingsIcon',
  <path d="M12 11l9 5-9 5-9-5zM7.5 13.5l9 5M16.5 13.5l-9 5M12 16V3M9.5 5.5L12 3l2.5 2.5" />,
);
export const ShowAllIcon = icon('ShowAllIcon', <path d="M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5" />);
export const FocusIcon = icon(
  'FocusIcon',
  <>
    <path d="M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5" />
    <circle cx="12" cy="12" r="3" />
  </>,
);
export const FlatViewIcon = icon(
  'FlatViewIcon',
  <path d="M4 8h11v12H4zM4 8l5-4h11v12l-5 4M15 8l5-4" />,
);
export const ShowOnlyIcon = icon(
  'ShowOnlyIcon',
  <>
    <path d="M12 7l5 2.5v5L12 17l-5-2.5v-5z" />
    <path
      d="M3 8V5a2 2 0 0 1 2-2h3M16 3h3a2 2 0 0 1 2 2v3M21 16v3a2 2 0 0 1-2 2h-3M8 21H5a2 2 0 0 1-2-2v-3"
      strokeDasharray="2 3"
    />
  </>,
);
export const SelectAllIcon = icon(
  'SelectAllIcon',
  <path d="M4 7V4h3M10 4h4M17 4h3v3M20 10v4M20 17v3h-3M14 20h-4M7 20H4v-3M4 14v-4M8 8h8v8H8z" />,
);
export const RenameIcon = icon(
  'RenameIcon',
  <path d="M4 20l1-5L15.5 4.5l4 4L9 19zM13 7l4 4M14 20h6" />,
);
export const HideIcon = icon(
  'HideIcon',
  <path d="M3 12c2-4 5.2-6 9-6s7 2 9 6c-2 4-5.2 6-9 6s-7-2-9-6zM4 20L20 4" />,
);
export const ShowIcon = icon(
  'ShowIcon',
  <>
    <path d="M3 12c2-4 5.2-6 9-6s7 2 9 6c-2 4-5.2 6-9 6s-7-2-9-6z" />
    <circle cx="12" cy="12" r="2.5" />
  </>,
);
export const DuplicateIcon = icon(
  'DuplicateIcon',
  <>
    <path d="M9 3h10a2 2 0 0 1 2 2v10" />
    <rect x="3" y="7" width="14" height="14" rx="2" />
    <path d="M10 11v6M7 14h6" />
  </>,
);
/** Two of them on one line: what happens to one happens to the other. */
export const DuplicateLinkedIcon = icon(
  'DuplicateLinkedIcon',
  <>
    <rect x="13" y="3" width="8" height="8" rx="2" />
    <rect x="3" y="13" width="8" height="8" rx="2" />
    <path d="M7 13V9a2 2 0 0 1 2-2h4M17 11v4a2 2 0 0 1-2 2h-4" />
  </>,
);
/** The same two, and the line between them is cut. */
export const MakeUniqueIcon = icon(
  'MakeUniqueIcon',
  <>
    <rect x="13" y="3" width="8" height="8" rx="2" />
    <rect x="3" y="13" width="8" height="8" rx="2" />
    <path d="M7 13v-2.5M10.5 7H13M17 11v2.5M13.5 17H11M8 8l-2-2M18 18l-2-2" />
  </>,
);
export const DeleteIcon = icon(
  'DeleteIcon',
  <path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5" />,
);
export const UndoIcon = icon('UndoIcon', <path d="M9 5L4 10l5 5M4 10h10a6 6 0 0 1 0 12h-3" />);
export const RedoIcon = icon('RedoIcon', <path d="M15 5l5 5-5 5M20 10H10a6 6 0 0 0 0 12h3" />);

// Editing one object. A filled part is the one that the tool is about.
const fill = { fill: 'currentColor', stroke: 'none' };
const dot = (x: number, y: number) => (
  <circle key={`${String(x)},${String(y)}`} cx={x} cy={y} r={2.5} {...fill} />
);
const cubeFaces = 'M12 3l8 4v10l-8 4-8-4V7zM4 7l8 4 8-4M12 11v10';

export const EditModeIcon = icon(
  'EditModeIcon',
  <>
    <path d="M5 7l7-4 7 4v9l-7 4-7-4z" />
    {[dot(5, 7), dot(12, 3), dot(19, 7), dot(19, 16), dot(12, 20), dot(5, 16)]}
  </>,
);
export const PointsIcon = icon(
  'PointsIcon',
  <>
    <path d={cubeFaces} strokeOpacity={0.45} />
    {[dot(12, 3), dot(4, 7), dot(20, 7), dot(12, 11), dot(4, 17), dot(20, 17), dot(12, 21)]}
  </>,
);
export const EdgesIcon = icon(
  'EdgesIcon',
  <>
    <path d={cubeFaces} strokeOpacity={0.45} />
    <path d="M4 7l8 4 8-4M12 11v10" strokeWidth={3} />
  </>,
);
export const FacesIcon = icon(
  'FacesIcon',
  <>
    <path d={cubeFaces} />
    <path d="M12 3l8 4-8 4-8-4z" {...fill} />
  </>,
);
export const ExtrudeIcon = icon(
  'ExtrudeIcon',
  <path d="M4 15l8 4 8-4M4 15v3l8 4 8-4v-3M4 11l8 4 8-4-3-1.5M4 11l3-1.5M12 11V2M9 5l3-3 3 3" />,
);
export const SpinIcon = icon(
  'SpinIcon',
  <>
    <path d="M12 2v20" strokeDasharray="2.5 2.5" />
    <path d="M15 4c0 4 4 5 4 9 0 3.5-2 5-3 7" strokeWidth={3} />
    <path d="M9 4c0 4-4 5-4 9 0 3.5 2 5 3 7" strokeOpacity={0.5} />
    <path d="M19 13c0 1.9-3.1 3.5-7 3.5S5 14.9 5 13" strokeOpacity={0.5} />
  </>,
);
export const ShearIcon = icon(
  'ShearIcon',
  <>
    <path d="M3 20h11l7-16H10z" />
    <path d="M3 20V4h4" strokeOpacity={0.5} strokeDasharray="2.5 2.5" />
  </>,
);
export const InsetIcon = icon(
  'InsetIcon',
  <>
    <path d="M3 3h18v18H3zM3 3l5 5M21 3l-5 5M21 21l-5-5M3 21l5-5" />
    <path d="M8 8h8v8H8z" fill="currentColor" />
  </>,
);
export const BevelIcon = icon(
  'BevelIcon',
  <>
    <path d="M14 4h6v16H4v-6" />
    <path d="M4 14A10 10 0 0 1 14 4" strokeWidth={3} />
    <path d="M4 9.5V4h5.5" strokeOpacity={0.5} strokeDasharray="2 2.5" />
  </>,
);
export const CutLoopIcon = icon(
  'CutLoopIcon',
  <>
    <path d="M4 7l8-4 8 4v10l-8 4-8-4zM4 7l8 4 8-4M12 11v10" />
    <path d="M4 12l8 4 8-4" strokeWidth={3} />
  </>,
);
export const KnifeIcon = icon(
  'KnifeIcon',
  <>
    <path d="M20.5 3.5l-7 7M17 2.5L21.5 7l-6.8 6.8-4.5-4.5z" />
    <path d="M10.2 9.3l4.5 4.5L6 18z" fill="currentColor" />
    <path d="M2.5 21.5h19" strokeDasharray="2.5 3" />
  </>,
);
export const SlideIcon = icon(
  'SlideIcon',
  <>
    <path d="M3 4h18M3 20h18" />
    <path d="M3 12h18" strokeWidth={3} />
    <path d="M9.5 7.5L12 5.5l2.5 2M9.5 16.5l2.5 2 2.5-2M12 6v3.5M12 14.5V18" />
  </>,
);
export const BisectIcon = icon(
  'BisectIcon',
  <>
    <path d="M5 9.5V4h14v3" strokeDasharray="2.5 2.5" />
    <path d="M5 16.5V20h14v-7.5" />
    <path d="M2 14.5L22 9" strokeWidth={3} />
  </>,
);
export const SelectLoopIcon = icon(
  'SelectLoopIcon',
  <>
    <path d="M5 7v10M19 7v10M12 10v10" />
    <ellipse cx="12" cy="7" rx="7" ry="3" strokeWidth={3} />
    <path d="M5 17c0 1.7 3.1 3 7 3s7-1.3 7-3" />
  </>,
);
export const SelectRingIcon = icon(
  'SelectRingIcon',
  <>
    <path d="M6 3v18M18 3v18" />
    <path d="M6 7h12M6 12h12M6 17h12" strokeWidth={3} />
  </>,
);
export const SubdivideIcon = icon(
  'SubdivideIcon',
  <>
    <path d="M4 4h16v16H4z" />
    <path d="M12 4v16M4 12h16" strokeDasharray="2.5 2.5" />
  </>,
);
/** More of them, and everywhere as many. */
export const RefineIcon = icon(
  'RefineIcon',
  <>
    <path d="M4 4h16v16H4z" />
    <path d="M9.3 4v16M14.7 4v16M4 9.3h16M4 14.7h16" strokeWidth={1.2} />
  </>,
);
/** The lines draw back to the rim. */
export const UnsubdivideIcon = icon(
  'UnsubdivideIcon',
  <>
    <path d="M4 4h16v16H4z" />
    <path d="M12 4v2.5M12 17.5V20M4 12h2.5M17.5 12H20" />
    <path d="M9.5 12h5" strokeWidth={3} />
  </>,
);
export const MergeIcon = icon(
  'MergeIcon',
  <>
    <path d="M3 4l5 5M5 9h3V6M21 4l-5 5M16 6v3h3M12 21v-5M9.5 18l2.5-2.5 2.5 2.5" />
    {dot(12, 11.5)}
  </>,
);
export const WeldIcon = icon(
  'WeldIcon',
  <>
    {dot(5, 19)}
    <path d="M7.5 16.5L13 11M9 10.5h4.5V15" />
    <circle cx="18" cy="6" r="3.5" />
  </>,
);
export const RipIcon = icon(
  'RipIcon',
  <path d="M9 3H3v18h6l-2.5-5 3-4-3-4zM16 3h5v18h-5l-2.5-5 3-4-3-4z" />,
);
export const FillIcon = icon(
  'FillIcon',
  <>
    <path d="M7 7h10v10H7z" fill="currentColor" strokeDasharray="2.5 2.5" />
    <path d="M3 3h18v18H3z" />
  </>,
);
export const BridgeIcon = icon(
  'BridgeIcon',
  <>
    <path d="M4 4v16M20 4v16" strokeWidth={3} />
    <path d="M4 6h16M4 18h16M4 12h16" strokeDasharray="2.5 2.5" />
  </>,
);
export const CloseHolesIcon = icon(
  'CloseHolesIcon',
  <>
    <path d="M3 3h18v18H3z" />
    <circle cx="12" cy="12" r="5" fill="currentColor" strokeDasharray="2.5 2.5" />
  </>,
);
export const MergeNearIcon = icon(
  'MergeNearIcon',
  <>
    <circle cx="12" cy="12" r="8.5" strokeDasharray="3 3" />
    {[dot(9, 11), dot(14, 9.5), dot(12.5, 15)]}
  </>,
);
export const DissolveFlatIcon = icon(
  'DissolveFlatIcon',
  <>
    <path d="M3 7h18v10H3z" />
    <path d="M9 7v10M15 7v10" strokeOpacity={0.5} strokeDasharray="2 2.5" />
  </>,
);
export const DeleteLooseIcon = icon(
  'DeleteLooseIcon',
  <>
    <path d="M3 13h8v8H3z" />
    <path d="M11 13l4-4" strokeDasharray="2 2.5" />
    {dot(15, 9)}
    <path d="M17 3l4 4M21 3l-4 4" />
  </>,
);
export const InflateIcon = icon(
  'InflateIcon',
  <>
    <path d="M5 5c4-2.5 10-2.5 14 0 2.5 4 2.5 10 0 14-4 2.5-10 2.5-14 0-2.5-4-2.5-10 0-14z" />
    <path d="M9 9h6v6H9z" strokeDasharray="2 2" />
  </>,
);
export const RelaxIcon = icon(
  'RelaxIcon',
  <>
    <path d="M3 10l3-6 3 6 3-6 3 6 3-6 3 6" strokeOpacity={0.5} />
    <path d="M3 19c3-4 6-4 9-2s6 2 9-2" strokeWidth={3} />
  </>,
);
export const ToSphereIcon = icon(
  'ToSphereIcon',
  <>
    <path d="M3 3h18v18H3z" strokeOpacity={0.5} />
    <circle cx="12" cy="12" r="6.5" strokeWidth={3} />
  </>,
);
export const ScatterIcon = icon(
  'ScatterIcon',
  <>
    <path d="M5 5h14v14H5z" strokeOpacity={0.5} strokeDasharray="2 2.5" />
    {[dot(4, 8), dot(16, 3.5), dot(20.5, 16), dot(8, 20.5), dot(13, 11.5)]}
  </>,
);
export const SimplifyIcon = icon(
  'SimplifyIcon',
  <>
    <path d="M12 3l9 7-3.5 10.5h-11L3 10z" strokeWidth={3} />
    <path
      d="M12 3v9M3 10l9 2 9-2M6.5 20.5L12 12l5.5 8.5"
      strokeOpacity={0.5}
      strokeDasharray="2 2.5"
    />
  </>,
);
export const TriangulateIcon = icon(
  'TriangulateIcon',
  <>
    <path d="M4 4h16v16H4z" />
    <path d="M4 20L20 4" strokeWidth={3} />
  </>,
);
export const JoinTrianglesIcon = icon(
  'JoinTrianglesIcon',
  <>
    <path d="M4 4h16v16H4z" />
    <path d="M4 20L20 4" strokeOpacity={0.5} strokeDasharray="2 2.5" />
    <path d="M7 7l3.5 3.5M10.5 7.5v3h-3M17 17l-3.5-3.5M13.5 16.5v-3h3" />
  </>,
);
export const SplitIcon = icon('SplitIcon', <path d="M3 4h8.5v8.5H20V21H3zM15.5 3H21v5.5h-5.5z" />);
export const DissolveIcon = icon(
  'DissolveIcon',
  <>
    <path d="M4 4h16v16H4z" />
    <path d="M12 7v0M12 12v0M12 17v0" strokeWidth={2.5} />
    <path d="M9 12H6.5M15 12h2.5" />
  </>,
);
export const SelectLinkedIcon = icon(
  'SelectLinkedIcon',
  <>
    <path d="M6 18L9 7l9-2-2 11zM9 7l7 9" />
    {[dot(6, 18), dot(9, 7), dot(18, 5), dot(16, 16)]}
  </>,
);
export const SelectInvertIcon = icon(
  'SelectInvertIcon',
  <>
    <path d="M4 4h16v16H4z" />
    <path d="M4 4h16L4 20z" {...fill} />
  </>,
);
export const SelectMoreIcon = icon(
  'SelectMoreIcon',
  <>
    <path d="M4 4h16v16H4z" strokeDasharray="3 3" />
    <path d="M12 8.5v7M8.5 12h7" />
  </>,
);
export const SelectLessIcon = icon(
  'SelectLessIcon',
  <>
    <path d="M4 4h16v16H4z" strokeDasharray="3 3" />
    <path d="M8.5 12h7" />
  </>,
);
export const SelectTraitIcon = icon(
  'SelectTraitIcon',
  <>
    <path d="M16 7V3H3v13h4M3 9h6M9 3v6" />
    <circle cx="14.5" cy="14.5" r="5" />
    <path d="M18.2 18.2L21.5 21.5" strokeWidth={3} />
  </>,
);
export const SelectSimilarIcon = icon(
  'SelectSimilarIcon',
  <>
    <path d="M3 3h7.5v7.5H3zM13.5 13.5H21V21h-7.5z" fill="currentColor" />
    <circle cx="17.25" cy="6.75" r="3.75" />
    <path d="M6.75 13.5L10.5 21H3z" />
  </>,
);
export const SelectPathIcon = icon(
  'SelectPathIcon',
  <>
    <path d="M4 4h16v16H4zM4 12h16M12 4v16" strokeOpacity={0.45} />
    <path d="M4 20v-8h8V4h8" strokeWidth={3} />
    {[dot(4, 20), dot(20, 4)]}
  </>,
);
export const SelectEveryIcon = icon(
  'SelectEveryIcon',
  <>
    <path d="M3 3h18v18H3z" />
    <path d="M3 3h6v6H3zM15 3h6v6h-6zM9 9h6v6H9zM3 15h6v6H3zM15 15h6v6h-6z" {...fill} />
  </>,
);
export const OpenEdgesIcon = icon(
  'OpenEdgesIcon',
  <>
    <path d="M3 3h18v18H3z" />
    <path d="M9 7.5h6l2.5 4.5-2.5 4.5H9L6.5 12z" strokeWidth={3} />
  </>,
);
export const CrowdedEdgesIcon = icon(
  'CrowdedEdgesIcon',
  <>
    <path d="M12 4L3 8v10l9-4M12 4l9 4v10l-9-4M12 4l3.5 7v10L12 14" />
    <path d="M12 4v10" strokeWidth={3} />
  </>,
);
export const InteriorFacesIcon = icon(
  'InteriorFacesIcon',
  <>
    <path d={cubeFaces} strokeOpacity={0.45} />
    <path d="M8 5l8 4v10l-8-4z" fill="currentColor" />
  </>,
);
export const LoosePartsIcon = icon(
  'LoosePartsIcon',
  <>
    <path d="M3 12h9v9H3z" />
    <path d="M9 7l8-4" strokeWidth={3} />
    {dot(18.5, 15)}
  </>,
);
export const SharpEdgesIcon = icon(
  'SharpEdgesIcon',
  <>
    <path d="M3 20L12 5l9 15M8.4 11a7 7 0 0 0 7.2 0" />
    {dot(12, 5)}
  </>,
);
export const SameSizeIcon = icon(
  'SameSizeIcon',
  <path d="M4 7h16M4 4v6M20 4v6M4 17h16M4 14v6M20 14v6" />,
);
export const SameDirectionIcon = icon(
  'SameDirectionIcon',
  <path d="M7 20V4M3.5 7.5L7 4l3.5 3.5M17 20V4M13.5 7.5L17 4l3.5 3.5" />,
);
export const SameCountIcon = icon(
  'SameCountIcon',
  <>
    <path d="M12 12L5 5M12 12l7-7M12 12l7 7M12 12l-7 7" />
    {dot(12, 12)}
  </>,
);
export const SmoothIcon = icon(
  'SmoothIcon',
  <>
    <circle cx="12" cy="12" r="9" />
    <path d="M7.5 10a5 5 0 0 1 3.5-3" />
  </>,
);
export const FlatIcon = icon(
  'FlatIcon',
  <path d="M8.3 3.5h7.4l5.3 5.2v6.6l-5.3 5.2H8.3L3 15.3V8.7zM3 8.7l9 1.3 9-1.3M12 10l3.7 10.5M12 10L8.3 20.5" />,
);
export const SmoothByAngleIcon = icon(
  'SmoothByAngleIcon',
  <>
    <path d="M3 20h18M3 20L17 6" />
    <path d="M12 20a9 9 0 0 0-2.6-6.4" />
  </>,
);
export const MarkSharpIcon = icon(
  'MarkSharpIcon',
  <>
    <path d="M3 9l9-5 9 5M3 9v7l9 4M21 9v7l-9 4" strokeOpacity={0.5} />
    <path d="M12 4v16" strokeWidth={3} />
  </>,
);
export const ClearSharpIcon = icon(
  'ClearSharpIcon',
  <>
    <path d="M3 9c3-3.3 6-5 9-5s6 1.7 9 5v7c-3 2.7-6 4-9 4s-6-1.3-9-4z" strokeOpacity={0.5} />
    <path d="M12 4v16" strokeDasharray="2 2.5" />
  </>,
);
export const MarkSeamIcon = icon(
  'MarkSeamIcon',
  <>
    <path d="M9 4H4v16h5M15 4h5v16h-5" strokeOpacity={0.5} />
    <path d="M12 3v18M9 7l6 2M9 12l6 2M9 17l6 2" />
  </>,
);
export const ClearSeamIcon = icon(
  'ClearSeamIcon',
  <>
    <path d="M4 4h16v16H4z" strokeOpacity={0.5} />
    <path d="M12 6v12" strokeDasharray="2 2.5" />
  </>,
);
/** A box that has been unfolded. */
export const UnwrapIcon = icon('UnwrapIcon', <path d="M9 3h6v6h6v6h-6v6H9v-6H3V9h6zM9 9h6v6H9z" />);
/** Pieces beside each other in a square. */
export const LayOutSquareIcon = icon(
  'LayOutSquareIcon',
  <>
    <path d="M3 3h18v18H3z" strokeOpacity={0.5} />
    <path d="M6 6h5v5H6zM14 6h4v7h-4zM6 14h5v4H6zM14 16h4v2h-4z" />
  </>,
);
/** They move closer together. */
export const PackPlacesIcon = icon(
  'PackPlacesIcon',
  <>
    <path d="M8 8h8v8H8z" strokeOpacity={0.5} />
    <path d="M3 3l5 5M4 8h4V4M21 3l-5 5M20 8h-4V4M3 21l5-5M4 16h4v4M21 21l-5-5M20 16h-4v4" />
  </>,
);
/** One on another. */
export const LayOutPiecesIcon = icon(
  'LayOutPiecesIcon',
  <path d="M4 4h11v11H4zM8 17.5V20h12V9h-2.5" />,
);
export const FixFacingIcon = icon(
  'FixFacingIcon',
  <path d="M4 20h16M7 20v-7M7 13l-2.5 2.5M7 13l2.5 2.5M17 20v-7M17 13l-2.5 2.5M17 13l2.5 2.5M8 6l3 3 5.5-6" />,
);
export const FlipFacingIcon = icon(
  'FlipFacingIcon',
  <path d="M3 12h18M8 9V3M8 3L5.5 5.5M8 3l2.5 2.5M16 15v6M16 21l-2.5-2.5M16 21l2.5-2.5" />,
);
export const SeparateIcon = icon(
  'SeparateIcon',
  <path d="M3 7h7v10H3zM14 5h7v10h-7zM10 20h9M16.5 17.5L19 20l-2.5 2.5" />,
);
export const JoinIcon = icon('JoinIcon', <path d="M4 4h9v5h7v11H9v-6H4zM9 14V9h4" />);
export const OriginBaseIcon = icon(
  'OriginBaseIcon',
  <>
    <path d="M5 4h14v14H5z" />
    {dot(12, 18)}
  </>,
);
/** What was turned stands straight, and is pinned down like that. */
export const ApplyTransformIcon = icon(
  'ApplyTransformIcon',
  <>
    <path d="M9 9h12v12H9z" />
    <path d="M12.5 15l2 2 3.5-4" />
    <path d="M5.5 14L2.5 8.5 10 3l3.5 3" strokeDasharray="2.5 2.5" />
  </>,
);
export const OriginCenterIcon = icon(
  'OriginCenterIcon',
  <>
    <path d="M5 4h14v14H5z" />
    {dot(12, 11)}
  </>,
);

/** A drop of paint in a circle of colours. */
export const MixColorIcon = icon(
  'MixColorIcon',
  <>
    <path d="M12 3a9 9 0 1 0 0 18c1.4 0 2-.9 2-1.9 0-1.4-1-1.6-1-2.8 0-1 .8-1.8 1.9-1.8H17a4 4 0 0 0 4-4C21 6.300 17 3 12 3z" />
    <path d="M7.500 12.500h.01M8.500 8h.01M13 6.700h.01M17 9.500h.01" strokeWidth={2.5} />
  </>,
);
/** A box with a landscape on its front. */
export const CoverIcon = icon(
  'CoverIcon',
  <>
    <path d="M3 8h13v13H3zM3 8l5-5h13v13l-5 5M16 8l5-5" />
    <path d="M3 18.500l3.500-4 2.500 2.500 2.500-3 4.500 5" />
  </>,
);
/** A pipette with a drop. */
export const TakeColorIcon = icon(
  'TakeColorIcon',
  <>
    <path d="M13.500 6.500l4 4M12 8l4.500-4.200a2.300 2.300 0 0 1 3.300 3.300L15.500 11.500M12 8L5.500 14.500 4.500 19.500 9.500 18.500 15.500 12" />
  </>,
);
