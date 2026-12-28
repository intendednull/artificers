// This standalone form never reads the parent URL, room, profile or save data.
// In the game the parent sends only allowlisted labels and a public build ID.
const $ = id => document.getElementById(id);
const embedded = window.parent !== window;
const areas = new Map(Object.entries({
  lab:'Lab', spellcraft:'Spellcraft', wardrobe:'Wardrobe', canvas:'World Canvas',
  lobby:'Lobby', match:'Match', practice:'Practice', results:'Match results', replay:'Replay',
}));
const plays = ['turns', 'live_standard', 'live_leader'];
const kinds = {
  bug:['What happened?', 'What were you doing? What did you expect?'],
  idea:['What would you change?', 'How would it make the game better?'],
  other:['What would you like to share?', 'Tell us about your playtest.'],
};
const message = $('message');
const buttons = document.querySelectorAll('#kinds input');
let context = null;
let busy = false;
let sent = false;
let composing = false;
const kind = () => document.querySelector('input[name=kind]:checked').value;

function status(text) {
  $('status').textContent = text;
  $('status').hidden = !text;
}

function validate() {
  const text = message.value;
  const n = Array.from(text).length;
  $('count').textContent = n + ' / 1200';
  let issue = '';
  if (n > 1200) issue = 'Shorten your note to 1200 characters.';
  else if (/[\u0000-\u0009\u000b-\u001f\u007f-\u009f\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/u.test(text)) issue = 'Remove hidden control characters or tabs.';
  else if (/(arp1-(?:answer|invite)-|[?#&](?:p|p2p|party|room|sync)=|secret=|token=)/i.test(text.replace(/\s/g,''))) issue = 'Remove invite links and private codes before sending.';
  message.setAttribute('aria-invalid', String(!!issue));
  $('send').disabled = busy || sent || composing || !!issue || !text.trim();
  return issue;
}

function refresh() {
  if (busy || sent) return;
  const [question,example] = kinds[kind()];
  $('prompt').textContent = question;
  message.placeholder = example;
  $('send').textContent = 'Send feedback';
  $('copy').hidden = true;
  status(validate());
}

function clear() {
  message.value = '';
  $('details').checked = false;
  buttons[0].checked = true;
  $('copy').hidden = true;
  status('');
}

function close() {
  if (busy) return;
  clear();
  if (embedded) {
    window.parent.postMessage('feedback-close', location.origin);
  } else {
    sent = false;
    $('receipt').hidden = true;
    $('compose').hidden = false;
    refresh();
    message.focus();
  }
}

function pending(state) {
  busy = state;
  for (const control of [message, ...buttons, $('details'), $('cancel'), $('close'), $('send'), $('copy')]) {
    control.disabled = state;
  }
  $('compose').setAttribute('aria-busy', String(state));
}

function errorText(code) {
  if (code === 429) return 'Too many notes just now. Keep this draft and try later.';
  if (code === 400 || code === 413) return 'Check the text and remove any private links.';
  if (code === 403 || code === 415) return 'Please use this form on the Artificers site.';
  if (code === 503) return 'The inbox is unavailable. Your draft is still here.';
  return 'Delivery could not be confirmed. You can copy the text or retry.';
}

async function send(event) {
  if (!event.isTrusted || busy || sent || validate() || $('send').disabled) return;
  // Exactly the text and type on this screen, plus an opt-in details line.
  const data = {kind:kind(), message:message.value.trim()};
  if (context && $('details').checked) data.details = context;
  pending(true);
  $('copy').hidden = true;
  $('send').textContent = 'Sending…';
  status('');
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 14000);
  let code = 0;
  try {
    const res = await fetch('/api/feedback', {
      method:'POST', mode:'same-origin', credentials:'omit', cache:'no-store',
      referrerPolicy:'origin', redirect:'error', signal:controller.signal,
      headers:{'Content-Type':'application/json','X-Artificers-Feedback':'1'},
      body:JSON.stringify(data),
    });
    code = res.status;
  } catch { /* Keep this text available for the player, never log it. */ }
  finally {
    clearTimeout(timer);
    pending(false);
  }
  if (code === 201) {
    sent = true;
    clear();
    $('compose').hidden = true;
    $('receipt').hidden = false;
    $('thanks').focus();
    return;
  }
  $('send').textContent = 'Try again';
  $('copy').hidden = false;
  status(errorText(code));
  validate();
}

$('copy').addEventListener('click', async event => {
  if (!event.isTrusted || busy || sent) return;
  try {
    await navigator.clipboard.writeText(message.value);
    if (!busy && !sent) status('Copied the note to your clipboard.');
  } catch {
    message.focus();
    message.select();
    status('Select Copy to keep the text.');
  }
});
for (const b of buttons) b.addEventListener('change', refresh);
message.addEventListener('input',refresh);
message.addEventListener('compositionstart',()=>{composing=true;validate()});
message.addEventListener('compositionend',()=>{composing=false;refresh()});
$('close').onclick = $('cancel').onclick = $('done').onclick = close;
$('send').addEventListener('click',send);
window.addEventListener('keydown', event => {
  if (event.key === 'Escape' && !event.repeat && !event.isComposing && embedded) {
    event.preventDefault();
    close();
  }
});
window.addEventListener('pagehide', clear);
if (embedded) {
  document.body.classList.add('embedded');
  $('back').hidden = true;
  $('close').hidden = false;
  $('cancel').textContent = 'Cancel';
  $('done').textContent = 'Return to game';
  window.addEventListener('message',event=>{
    if(event.origin !== location.origin || event.source !== window.parent) return;
    if(event.data === 'feedback-cancel') {close();return;}
    if(context || event.data?.type !== 'feedback-game') return;
    const {area, layout, build, paused, play, playName} = event.data;
    if (!areas.has(area) || !['touch','desktop'].includes(layout)) return;
    context = {area,layout};
    const parts=[areas.get(area),layout==='touch'?'Touch':'Desktop'];
    if(plays.includes(play)) {
      context.play = play;
      parts.splice(1, 0, String(playName).slice(0, 40));
    }
    if(typeof build==='string' && /^[0-9a-f]{6,16}$/.test(build)) {
      context.build = build;
      parts.push('Build ' + build);
    }
    $('info').textContent = parts.join(' · ');
    $('include').hidden = false;
    // Shown to the player only. It never joins the details they can send.
    if(paused === true) $('timer').textContent = 'Your match is paused while you write.';
    $('timer').hidden = !['match','practice'].includes(area);
    if(layout==='desktop') message.focus();
  });
  window.parent.postMessage('feedback-ready', location.origin);
}
refresh();
