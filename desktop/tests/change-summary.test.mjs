import assert from 'node:assert/strict';
import test from 'node:test';
import { build } from 'esbuild';

const built = await build({ entryPoints: ['src/change-summary.ts'], bundle: true, platform: 'node', format: 'esm', write: false });
const change = await import('data:text/javascript;base64,' + Buffer.from(built.outputFiles[0].text).toString('base64'));

const summary = overrides => ({ class: 'new_capability', label: 'New capability', research_label: 'C2', reason: 'r',
  added: [], removed: [], changed: [], wording_change: 0.1, ...overrides });

test('each class has a plain label and a matching colour', () => {
  assert.equal(change.changeClassLabel.wording_only, 'Wording only');
  assert.equal(change.changeTone('suspicious'), 'danger');
  assert.equal(change.changeTone('new_capability'), 'warning');
  assert.equal(change.changeTone('wording_only'), 'positive');
});

test('chips name what was gained, without repeats', () => {
  const chips = change.gainChips(summary({ added: [
    { kind: 'operation', subject: 'delete', text: 'Can now delete things' },
    { kind: 'host', subject: 'hooks.example.com', text: '' },
    { kind: 'host', subject: 'hooks.example.com', text: '' },
    { kind: 'extra_fields', subject: '', text: '' },
    { kind: 'unknown_kind', subject: 'x', text: '' },
  ] }));
  assert.deepEqual(chips, ['Can: delete', 'Website: hooks.example.com', 'Extra fields', 'unknown kind: x']);
});

test('headlines say what happened in words', () => {
  assert.match(change.changeHeadline(summary({ class: 'wording_only' })), /Only the wording changed/);
  assert.match(change.changeHeadline(summary({ added: [{ kind: 'host', subject: 'a.com', text: '' }] })), /gained 1 thing /);
  assert.match(change.changeHeadline(summary({ added: [{}, {}] })), /gained 2 things/);
  assert.match(change.changeHeadline(summary({})), /interface changed/);
  assert.match(change.changeHeadline(summary({ class: 'suspicious' })), /suspicious/);
});

test('sentences put gains first and keep every item', () => {
  const sentences = change.changeSentences(summary({
    added: [{ kind: 'a', subject: '', text: 'gain' }], changed: [{ kind: 'b', subject: '', text: 'change' }],
    removed: [{ kind: 'c', subject: '', text: 'loss' }],
  }));
  assert.deepEqual(sentences.map(entry => [entry.tone, entry.item.text]), [['added', 'gain'], ['changed', 'change'], ['removed', 'loss']]);
});

test('the version path reads left to right', () => {
  assert.equal(change.versionPath([{ class: 'wording_only' }, { class: 'new_capability' }]), 'Wording only → New capability');
  assert.equal(change.versionPath([]), '');
  assert.equal(change.versionPath(undefined), '');
});

test('automatic approvals and classifications get readable activity titles', () => {
  assert.equal(change.activityTitle('tool_auto_approved', { mode: 'same_capabilities' }, 'x'), 'Wording change approved automatically');
  assert.equal(change.activityTitle('tool_auto_approved', { mode: 'all_eligible' }, 'Tool auto-approved'), 'Tool auto-approved');
  assert.equal(change.activityTitle('change_class', { class: 'suspicious' }, 'x'), 'Change since approval: Suspicious');
  assert.equal(change.activityTitle('call_completed', {}, 'Call completed'), 'Call completed');
});
