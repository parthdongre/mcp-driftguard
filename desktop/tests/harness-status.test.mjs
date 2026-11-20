import assert from 'node:assert/strict';
import test from 'node:test';
import { build } from 'esbuild';

const built = await build({ entryPoints: ['src/harness-status.ts'], bundle: true, platform: 'node', format: 'esm', write: false });
const status = await import('data:text/javascript;base64,' + Buffer.from(built.outputFiles[0].text).toString('base64'));

const route = (overrides) => ({
  source_id: 'gateway:cursor:notes', server_id: 'notes', kind: 'gateway', client_id: 'cursor',
  client_label: 'Cursor', active: false, stopped: false, tools: [], ...overrides,
});

test('an app with an active gateway route is routed', () => {
  const apps = status.appStatuses([route({ active: true })]);
  assert.deepEqual(apps, [{ id: 'cursor', label: 'Cursor', state: 'routed', servers: 1 }]);
});

test('a gateway route without a running process is reported as not running', () => {
  assert.equal(status.appStatuses([route({ active: false })])[0].state, 'not_running');
});

test('a stopped route is paused, but an active route on the same app wins', () => {
  assert.equal(status.appStatuses([route({ stopped: true, active: true })])[0].state, 'paused');
  const mixed = status.appStatuses([
    route({ server_id: 'a', active: true }),
    route({ server_id: 'b', stopped: true }),
  ]);
  assert.equal(mixed[0].state, 'routed');
  assert.equal(mixed[0].servers, 2);
});

test('review-only observations are monitored, not routed', () => {
  const apps = status.appStatuses([route({ kind: 'review', client_id: 'claude', client_label: 'Claude Code', server_id: 'docs' })]);
  assert.deepEqual(apps, [{ id: 'claude', label: 'Claude Code', state: 'monitored', servers: 1 }]);
});

test('routes without a client, such as imported definitions, are not AI apps', () => {
  assert.deepEqual(status.appStatuses([route({ kind: 'review', client_id: null, client_label: null, server_id: 'import' })]), []);
});

test('labels stay in plain language', () => {
  assert.equal(status.appStatusLabel('routed'), 'Routed');
  assert.equal(status.appStatusLabel('monitored'), 'Monitored only');
});
test('only apps whose system policy is installed are named as enforced', () => {
  const state = (installed) => ({ installed, url: installed ? 'https://127.0.0.1:8443/mcp' : null });
  assert.deepEqual(status.enforcedApps(null), []);
  assert.deepEqual(status.enforcedApps({ codex: state(false), claude_code: state(false), approvals: '' }), []);
  assert.deepEqual(status.enforcedApps({ codex: state(true), claude_code: state(false), approvals: '' }), ['Codex']);
  assert.deepEqual(status.enforcedApps({ codex: state(false), claude_code: state(true), approvals: '' }), ['Claude Code']);
  assert.deepEqual(status.enforcedApps({ codex: state(true), claude_code: state(true), approvals: '' }), ['Codex', 'Claude Code']);
  // An older engine that does not know this action, or a partial reply, must not throw.
  assert.deepEqual(status.enforcedApps({ approvals: '' }), []);
});
