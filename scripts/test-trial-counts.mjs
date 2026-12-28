// node --test scripts/test-trial-counts.mjs
import assert from 'node:assert/strict';
import {test} from 'node:test';
import {measure, read, table} from './trial-counts.mjs';

const LOG = `2026-12-28T01:00:00Z app[abc] fra [info]relay: trial rules=standard seats=2 players=1 seconds=80 end=player idle=0 quits=0 knockouts=6 taken=0
2026-12-28T01:02:00Z app[abc] fra [info]relay: join machine=m outcome=joined via=direct
2026-12-28T01:03:00Z app[abc] fra [info]relay: trial rules=leader seats=4 players=3 seconds=100 end=idle_player idle=1 quits=0 knockouts=12 taken=4
relay: trial rules=leader seats=4 players=2 seconds=20 end=abandoned idle=0 quits=2
relay: trial rules=leader seats=6 players=5 seconds=120 end=bot idle=0 quits=1 knockouts=20 taken=7
`;

test('trials are read from any log and added up by their rules', () => {
  const all = read(LOG);
  assert.equal(all.length, 4);
  const m = measure(all, all.filter((t) => t.rules === 'leader'));
  assert.equal(m['Trials'], '3 of 4 (75%)');
  assert.equal(m['Median length of finished ones'], '110 s');
  assert.equal(m['Won by an idle player'], '1 of 2 (50%)');
  assert.equal(m['Knockouts in a trial'], '16.0');
  assert.equal(m['Idle players'], '1 of 10 (10%)');
  assert.equal(m['Players who left early'], '3 of 10 (30%)');
  assert.equal(m['Abandoned by everybody'], '1 of 3 (33%)');
  assert.match(table(all), /^\| \| standard \| leader \|\n/);
});

test('an empty log makes an empty table, not an error', () => {
  assert.match(table(read('')), /\| Trials \| – \| – \|/);
});
