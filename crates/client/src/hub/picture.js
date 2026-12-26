// The picture of Practice, which the Lab's doorway also shows. The browser decodes it, off the main
// thread, and the game hands the result to the graphics side as it is. Reading the pixels back
// through a canvas instead would change some of them in browsers that guard against tracking.
//
// The download starts as soon as the game itself has arrived, so it uses the seconds of start-up.
// The Lab's music starts then too. On a slow line it goes first: without the music the Lab is silent,
// without this only the view through its doorway is dark. (On a faster line that order would lose time:
// the page is too busy starting the game to begin a download when the other ends.)

const SMALL = 'assets/sluice-5acb00b4ce58ac7c.webp';
// The same pixels, for a browser that can't decode the first: Safari 15 on macOS 10.15.
const PLAIN = 'sluice.png';
let first = null;
const music = window.__artificers_music_preload?.menuTrack;
const SLOW = 12_000; // the game file took this long, so the music takes longer than the start-up
const LONGEST = 15_000; // for music that never comes

async function fetched(name) {
  const r = await fetch(new URL(name, document.baseURI));
  if (!r.ok) throw new Error(`${r.status} for ${name}`);
  return r.blob();
}

function ask() {
  if (!first) {
    const slow = music && performance.now() > SLOW;
    first = slow
      ? Promise.race([music, new Promise((r) => setTimeout(r, LONGEST))]).catch(() => {}).then(() => fetched(SMALL))
      : fetched(SMALL);
    first.catch(() => {}); // reported once the game asks
  }
  return first;
}
window.addEventListener('artificers-downloaded', ask, { once: true });

// The pixels as they are in the file: no colour conversion, and there is no transparency.
const decode = (blob) => createImageBitmap(blob, { colorSpaceConversion: 'none', premultiplyAlpha: 'none' });

export async function picture_load(arrived, failed) {
  try {
    const blob = await ask();
    arrived(await decode(blob).catch(async () => decode(await fetched(PLAIN))));
  } catch (e) {
    failed(String(e));
  }
}
