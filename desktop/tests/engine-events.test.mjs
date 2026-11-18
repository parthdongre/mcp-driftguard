import assert from 'node:assert/strict';
import test from 'node:test';
import { build } from 'esbuild';

const built = await build({ entryPoints: ['src/engine-events.ts'], bundle: true, platform: 'node', format: 'esm', write: false });
const events = await import('data:text/javascript;base64,' + Buffer.from(built.outputFiles[0].text).toString('base64'));

const ask = (id, extra = {}) => ({ id, tool_name: 'write_file', source: 's', sha256: 'a', reason: 'r', created_at: 'x', expires_at: 'y', ...extra });

test('only well-formed engine events are accepted', () => {
  assert.deepEqual(events.parseEngineEvent({ event: 'changed' }), { event: 'changed' });
  assert.deepEqual(events.parseEngineEvent({ event: 'ready', extra: 1 }), { event: 'ready' });
  for (const bad of [null, 'changed', 42, {}, { event: 'unknown' }, { event: 'asks' }, { event: 'asks', asks: 'x' }]) {
    assert.equal(events.parseEngineEvent(bad), null, JSON.stringify(bad));
  }
});

test('malformed requests in an asks event are dropped, valid ones kept', () => {
  const parsed = events.parseEngineEvent({ event: 'asks', asks: [ask(1), { id: 'x' }, null, { id: 2 }, ask(3)] });
  assert.deepEqual(parsed.asks.map(item => item.id), [1, 3]);
});

test('state counts changes and keeps the current requests', () => {
  let state = events.initialEngineState;
  state = events.reduceEngineEvent(state, { event: 'ready' });
  assert.equal(state.connected, true);
  const afterReady = state.version;
  state = events.reduceEngineEvent(state, { event: 'changed' });
  assert.equal(state.version, afterReady + 1);
  state = events.reduceEngineEvent(state, { event: 'asks', asks: [ask(5)] });
  assert.equal(state.asks.length, 1);
  assert.equal(state.version, afterReady + 1, 'a request update is not a data change');
  state = events.reduceEngineEvent(state, { event: 'disconnected' });
  assert.equal(state.connected, false);
  assert.equal(state.asks.length, 1, 'requests stay visible until the engine says otherwise');
  state = events.reduceEngineEvent(state, { event: 'asks', asks: [] });
  assert.equal(state.asks.length, 0);
});

test('screens poll slowly while events flow and normally when they do not', () => {
  assert.equal(events.fallbackInterval(false, 2500), 2500);
  assert.equal(events.fallbackInterval(true, 2500), 30000);
  assert.equal(events.fallbackInterval(true, 5000), 60000);
});

test('the countdown never goes negative or invalid', () => {
  const now = Date.parse('2026-01-01T00:00:10Z');
  assert.equal(events.secondsLeft({ expires_at: '2026-01-01T00:00:40Z' }, now), 30);
  assert.equal(events.secondsLeft({ expires_at: '2026-01-01T00:00:10.4Z' }, now), 1);
  assert.equal(events.secondsLeft({ expires_at: '2026-01-01T00:00:00Z' }, now), 0);
  assert.equal(events.secondsLeft({ expires_at: 'not a date' }, now), 0);
});
