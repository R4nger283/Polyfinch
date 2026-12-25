/**
 * What draws the 3D view, e.g. `ANGLE (Intel, Intel(R) UHD Graphics Direct3D11 …)`; null when
 * WebGL 2 does not work here. Asked with a canvas of its own, so it also answers after a crash.
 */
export function graphicsCard(): string | null {
  try {
    const context = document.createElement('canvas').getContext('webgl2');
    if (!context) return null;
    const details = context.getExtension('WEBGL_debug_renderer_info');
    const name: unknown = context.getParameter(
      details ? details.UNMASKED_RENDERER_WEBGL : context.RENDERER,
    );
    // A page may only have a few of them.
    context.getExtension('WEBGL_lose_context')?.loseContext();
    return String(name);
  } catch {
    return null;
  }
}
