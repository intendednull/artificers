// Live Trial input between rendered frames (`early_input.rs`). A dumb executor: it holds no game
// state and only forwards raw events; Rust decides what, if anything, to send.
//
// - keydown / keyup on the game canvas, where the game itself reads keys (auto-repeat flagged, and
//   whether a text field has focus); a report's form lives in an iframe, whose keys never reach it;
// - `?early_input=0` turns this path off (A/B measurements, a safety valve);
// - pointerdown on the game canvas, in canvas logical px (only `pointerType === 'mouse'` may cast
//   early: touch stays on the frame path);
// - blur, the page hiding, and pointercancel release everything;
// - a 60 Hz timer while the page is visible.

let installed = false;

function typingTarget(el) {
  if (!el) return false;
  const tag = el.tagName;
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || el.isContentEditable === true;
}

export function early_install(onKey, onPointer, onRelease, onTick) {
  if (installed) return;
  if (new URLSearchParams(location.search).get('early_input') === '0') return;
  const canvas = document.getElementById('artificers');
  if (!canvas) return;
  installed = true;
  const key = (down) => (e) => {
    try {
      onKey(e.code || '', down, e.repeat === true, typingTarget(document.activeElement));
    } catch (_) {}
  };
  canvas.addEventListener('keydown', key(true), { capture: true, passive: true });
  canvas.addEventListener('keyup', key(false), { capture: true, passive: true });
  {
    canvas.addEventListener(
      'pointerdown',
      (e) => {
        const r = canvas.getBoundingClientRect();
        try {
          onPointer(e.clientX - r.left, e.clientY - r.top, e.button, e.pointerType === 'mouse');
        } catch (_) {}
      },
      { capture: true, passive: true },
    );
  }
  const release = () => {
    try {
      onRelease();
    } catch (_) {}
  };
  window.addEventListener('blur', release);
  window.addEventListener('pointercancel', release, { capture: true });
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) release();
  });
  setInterval(() => {
    if (document.hidden) return;
    try {
      onTick();
    } catch (_) {}
  }, 1000 / 60);
}
