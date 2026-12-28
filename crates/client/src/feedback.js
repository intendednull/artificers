// A separate document keeps the note out of the game keyboard, URL, action
// history and snapshots. Only fixed enums, the name of the play style, whether
// the match is paused and a public asset hash go in.
let opened = null;

export function feedbackActive() {
  return !!opened?.open;
}

function build() {
  for (const resource of performance.getEntriesByType('resource')) {
    const url = new URL(resource.name, location.href);
    if (url.origin !== location.origin) continue;
    const match = /^\/client-([a-f0-9]{6,16})_bg\.wasm$/.exec(url.pathname);
    if (match) return match[1];
  }
  return null;
}

export function openFeedback(area, touch, paused, play, playName) {
  if (feedbackActive()) return true;
  const before = document.activeElement;
  const dialog = document.createElement('dialog');
  dialog.setAttribute('aria-label', 'Private playtest feedback');
  dialog.dataset.qa = 'overlay.feedback';
  dialog.style.cssText = 'position:fixed;inset:0;margin:0;border:0;padding:0;width:100%;height:100%;max-width:none;max-height:none;background:transparent;overflow:hidden;';
  const frame = document.createElement('iframe');
  frame.title = 'Feedback for Artificers';
  frame.referrerPolicy = 'no-referrer';
  frame.style.cssText = 'position:absolute;inset:0;width:100%;height:100%;border:0;background:transparent;touch-action:auto;';
  // Never forward the game URL or the current address bar's invite.
  frame.src = '/feedback/index.html';
  const fallback = document.createElement('button');
  fallback.textContent = 'Close feedback';
  fallback.style.cssText = 'position:absolute;left:50%;top:50%;transform:translate(-50%,-50%);color:#fee2a4;background:#15232f;border:1px solid #b98646;padding:15px;font-size:16px';
  const close = () => {
    if (opened !== dialog) return;
    window.removeEventListener('message', receive);
    opened = null;
    dialog.close();
    dialog.remove();
    const target = before instanceof HTMLElement && before !== document.body && before.isConnected
      ? before : document.querySelector('canvas');
    target?.focus({preventScroll:true});
  };
  const receive = event => {
    if (event.origin !== location.origin || event.source !== frame.contentWindow) return;
    if (event.data === 'feedback-close') close();
    if (event.data === 'feedback-ready') {
      fallback.hidden = true;
      frame.contentWindow.postMessage({
        type:'feedback-game', area, layout:touch ? 'touch' : 'desktop', build:build(), paused, play, playName,
      }, location.origin);
      frame.focus();
    }
  };
  fallback.addEventListener('click', close);
  dialog.addEventListener('cancel', event => {
    event.preventDefault();
    if (!fallback.hidden) close();
    else frame.contentWindow?.postMessage('feedback-cancel',location.origin);
  });
  dialog.append(frame, fallback);
  window.addEventListener('message', receive);
  document.body.append(dialog);
  opened = dialog;
  try {
    dialog.showModal();
  } catch {
    close();
    return false;
  }
  return true;
}
