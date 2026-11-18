import assert from 'node:assert/strict';
import test from 'node:test';
import { build } from 'esbuild';

const built = await build({ entryPoints: ['src/rule-utils.ts'], bundle: true, platform: 'node', format: 'esm', write: false });
const rules = await import('data:text/javascript;base64,' + Buffer.from(built.outputFiles[0].text).toString('base64'));
const form = overrides => ({ ...rules.emptyRuleForm, server: 'files', tool: 'read_file', ...overrides });

test('a folder rule needs an argument name and absolute folders', () => {
  const request = rules.buildRuleRequest(form({ kind: 'path_prefix', arg: 'path', allow: '/work\n C:\\Users\\Me\\Docs \n/work' }));
  assert.deepEqual(request, { action: 'set_argument_rule', server_id: 'files', tool_name: 'read_file', kind: 'path_prefix', arg: 'path', config: { allow: ['/work', 'C:\\Users\\Me\\Docs'] } });
  assert.throws(() => rules.buildRuleRequest(form({ kind: 'path_prefix', arg: 'path', allow: 'notes' })), /absolute/);
  assert.throws(() => rules.buildRuleRequest(form({ kind: 'path_prefix', arg: '', allow: '/work' })), /argument/);
  assert.throws(() => rules.buildRuleRequest(form({ kind: 'path_prefix', arg: 'path', allow: '' })), /allowed/);
  assert.throws(() => rules.buildRuleRequest(form({ kind: 'path_prefix', arg: 'a b', allow: '/work' })), /argument/);
});

test('a website rule takes names, not addresses', () => {
  const request = rules.buildRuleRequest(form({ kind: 'url_host', arg: 'url', allow: 'docs.example.com\n*.cloudflare.com' }));
  assert.deepEqual(request.config.allow, ['docs.example.com', '*.cloudflare.com']);
  for (const bad of ['https://example.com', 'example.com/path', 'bad host', '-bad.com', 'a..b', '*.']) {
    assert.throws(() => rules.buildRuleRequest(form({ kind: 'url_host', arg: 'url', allow: bad })), /website name/, bad);
  }
});

test('a rate rule keeps its numbers within the engine limits', () => {
  assert.deepEqual(rules.buildRuleRequest(form({ kind: 'max_calls', max: '5', window: '30' })).config, { max: 5, window_seconds: 30 });
  for (const [max, window] of [['0', '30'], ['1.5', '30'], ['x', '30'], ['100001', '30'], ['5', '0'], ['5', '86401']]) {
    assert.throws(() => rules.buildRuleRequest(form({ kind: 'max_calls', max, window })), /Choose/, `${max}/${window}`);
  }
});

test('an ask rule needs only a server and a tool, and scopes must be filled in', () => {
  assert.equal(rules.buildRuleRequest(form({ kind: 'ask', server: '*', tool: '*' })).kind, 'ask');
  assert.throws(() => rules.buildRuleRequest(form({ kind: 'ask', server: ' ' })), /server/);
  assert.throws(() => rules.buildRuleRequest(form({ kind: 'ask', tool: 'x'.repeat(129) })), /tool/);
});

test('rules are described in plain language', () => {
  const rule = { id: 1, server_id: 'files', tool_name: '*', arg: 'path', kind: 'path_prefix', config: { allow: ['/work'] }, created_at: '' };
  assert.equal(rules.describeRule(rule), 'every tool on files may only use "path" inside /work.');
  assert.equal(rules.describeRule({ ...rule, kind: 'max_calls', server_id: '*', tool_name: 'send', config: { max: 3, window_seconds: 60 } }), 'At most 3 calls in 60 seconds for send on every server.');
  assert.equal(rules.describeRule({ ...rule, kind: 'ask' }), 'Ask before running every tool on files.');
});
