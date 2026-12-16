// Optional refraction on one small decorative surface. Controls remain real DOM and usable
// without a GPU. The rasterizer sees only our static ambient background, never user content.
let lens;
let loading;
let wanted = false;
let reduced = false;
const motion = matchMedia('(prefers-reduced-motion: reduce)');
const transparency = matchMedia('(prefers-reduced-transparency: reduce)');

function destroy() {
  for (const item of [lens].flat()) item?.destroy();
  lens = undefined;
  document.documentElement.classList.remove('liquid-active');
}

async function update() {
  if (
    !wanted ||
    reduced ||
    motion.matches ||
    transparency.matches ||
    navigator.connection?.saveData ||
    document.visibilityState !== 'visible'
  ) {
    destroy();
    return;
  }
  if (lens || loading) return;
  loading = import('./vendor/liquidGL.js');
  try {
    await loading;
    if (
      !wanted ||
      reduced ||
      motion.matches ||
      transparency.matches ||
      document.visibilityState !== 'visible'
    )
      return;
    lens = window.liquidGL({
      engine: 'webgl',
      snapshot: '#glass-backdrop',
      target: '.header-lens',
      content: false,
      resolution: 0.75,
      zIndex: 1,
      refraction: 0.015,
      bevelDepth: 0.045,
      bevelWidth: 0.14,
      frost: 1.5,
      shadow: false,
      specular: false,
      tilt: false,
      interaction: 'none',
      reveal: 'none',
      tint: 'rgba(24, 34, 48, 0.42)',
    });
    document.documentElement.classList.add('liquid-active');
  } catch {
    destroy();
    // CSS glass is the baseline. A failed import or unavailable GPU never blocks controls.
  } finally {
    loading = undefined;
  }
}

export function syncGlass(enabled, reducedMotion) {
  wanted = enabled;
  reduced = reducedMotion;
  void update();
}

document.addEventListener('visibilitychange', update);
motion.addEventListener('change', update);
transparency.addEventListener('change', update);
