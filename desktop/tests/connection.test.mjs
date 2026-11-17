import assert from 'node:assert/strict';
import test from 'node:test';
import { execFileSync } from 'node:child_process';
import { build } from 'esbuild';
const pythonCommand = process.env.DRIFTGUARD_TEST_PYTHON ?? (process.platform === 'win32' ? 'python' : 'python3');
const built = await build({ entryPoints: ['src/connection-utils.ts'], bundle: true, platform: 'node', format: 'esm', write: false });
const utils = await import('data:text/javascript;base64,' + Buffer.from(built.outputFiles[0].text).toString('base64'));

test('connection profile keeps literal arguments and only environment names', () => {
  const profile = utils.buildProfile('notes', JSON.stringify(['/opt/server', 'a b', '$(never-execute)']), '/opt/work', '2025-11-25', 'API_TOKEN, API_TOKEN');
  assert.deepEqual(profile.argv, ['/opt/server', 'a b', '$(never-execute)']);
  assert.deepEqual(profile.pass_env, ['API_TOKEN']);
  assert.throws(() => utils.buildProfile('notes', '["python"]', '/opt/work', '2025-11-25', 'TOKEN=secret'));
  assert.throws(() => utils.buildProfile('notes', '"python server.py"', '/opt/work', '2025-11-25', ''));
  assert.throws(() => utils.buildProfile('notes', '["python"]', 'relative', '2025-11-25', ''));
});

test('client setup binds the installed runtime and shared store without shell quoting', () => {
  const runtime = { engine_available: true, packaged: true, gateway_argv: ['C:\\Program Files\\DriftGuard\\engine.exe', 'gateway'], state_path: 'C:\\Users\\Parth\\guard.sqlite3' };
  const config = utils.buildClientConfig(runtime, 'C:\\Users\\Parth\\notes.json', 'notes').mcpServers.notes;
  assert.equal(config.command, runtime.gateway_argv[0]);
  assert.deepEqual(config.args, ['gateway', 'serve', '--config', 'C:\\Users\\Parth\\notes.json', '--state', runtime.state_path]);
  assert.throws(() => utils.buildClientConfig({ ...runtime, engine_available: false }, '/tmp/profile.json', 'notes'));
  assert.throws(() => utils.buildClientConfig(runtime, 'relative.json', 'notes'));
});

test('Codex setup round-trips through a TOML parser with literal paths and arguments', () => {
  const runtime = { engine_available: true, packaged: false, gateway_argv: ['/opt/My App/python', '-I', '-m', 'driftguard.gateway_cli'], state_path: '/tmp/Parth "notes"/guard.sqlite3' };
  const setup = utils.buildClientSetup(runtime, '/tmp/a b/profile.json', 'notes.v1', 'codex');
  const parsed = JSON.parse(execFileSync(pythonCommand, ['-c', 'import json,sys,tomllib; print(json.dumps(tomllib.loads(sys.stdin.read())))'], { input: setup.text, encoding: 'utf8' }));
  assert.equal(parsed.mcp_servers['notes.v1'].command, runtime.gateway_argv[0]);
  assert.deepEqual(parsed.mcp_servers['notes.v1'].args, [...runtime.gateway_argv.slice(1), 'serve', '--config', '/tmp/a b/profile.json', '--state', runtime.state_path]);
  assert.equal(setup.filename, 'driftguard-codex.toml');
  const claude = utils.buildClientSetup(runtime, '/tmp/profile.json', 'notes', 'claude');
  assert.equal(JSON.parse(claude.text).mcpServers.notes.command, runtime.gateway_argv[0]);
  assert.throws(() => utils.buildClientSetup(runtime, '/tmp/profile.json', 'bad\nentry', 'codex'));
  assert.throws(() => utils.buildClientSetup(runtime, '/tmp/profile.json', 'notes', 'unknown'));
});

test('HTTP setup exports only explicit authentication references', () => {
  const profile = utils.buildHttpProfile('remote', 'https://fixture.invalid/mcp', '2025-11-25', 'vault', '');
  assert.equal(profile.use_os_vault, true);
  assert.equal('secret' in profile, false);
  const environment = utils.buildHttpProfile('remote', 'https://fixture.invalid/mcp', '2025-11-25', 'environment', 'MCP_TOKEN');
  assert.equal(environment.auth_token_env, 'MCP_TOKEN');
  for (const url of ['http://fixture.invalid', 'https://user:password@fixture.invalid', 'https://fixture.invalid?token=secret', 'https://fixture.invalid/ bad']) {
    assert.throws(() => utils.buildHttpProfile('remote', url, '2025-11-25', 'none', ''));
  }
});
