// Creating a room or a party asks once more when the first request met a relay that was just
// stopping (crates/relay/src/idle.rs). Both copies of the helper are read from the shipped source.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { test } from 'node:test';

const repo = new URL('../', import.meta.url);
const helpers = [
  ['room', 'crates/client/src/relay_link.rs', 'post_twice'],
  ['party', 'crates/client/src/party.js', 'postTwice'],
];
for (const [what, file, name] of helpers) {
  const text = await readFile(new URL(file, repo), 'utf8');
  const source = text.match(new RegExp(`async function ${name}\\(url, init\\) \\{[\\s\\S]*?\\n\\}`))?.[0];
  assert(source && text.split(`${name}(url, {`).length === 2, `${file} uses ${name} for its one POST`);
  const run = async (answers, signal = { aborted: false }) => {
    let asked = 0;
    const fetch = async () => {
      const a = answers[asked++];
      if (a === 'lost') throw new TypeError('network');
      if (a === 'aborted') { signal.aborted = true; throw new Error('aborted'); }
      return { status: a };
    };
    const post = new Function('fetch', 'setTimeout', `${source}; return ${name};`)(fetch, (f) => f());
    const end = await post('/x', { signal }).then((r) => r.status, (e) => e.message);
    return [end, asked];
  };
  test(`a ${what} is asked for twice only when the first request was lost`, async () => {
    assert.deepEqual(await run([201]), [201, 1]);
    assert.deepEqual(await run([429]), [429, 1], 'a refusal is an answer');
    for (const lost of ['lost', 502, 503, 504]) assert.deepEqual(await run([lost, 201]), [201, 2]);
    assert.deepEqual(await run(['lost', 'lost']), ['network', 2]);
    assert.deepEqual(await run([502, 502]), [502, 2]);
    assert.deepEqual(await run(['aborted']), ['aborted', 1], 'given up is given up');
  });
}
