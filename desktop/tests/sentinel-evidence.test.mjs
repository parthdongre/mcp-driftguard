import assert from 'node:assert/strict';
import test from 'node:test';
import { build } from 'esbuild';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { fileURLToPath } from 'node:url';
import { readFile, writeFile, unlink } from 'node:fs/promises';

const built = await build({ entryPoints: [fileURLToPath(new URL('../src/SentinelCallEvidence.tsx', import.meta.url))], bundle: true, platform: 'node', format: 'esm', jsx: 'automatic', packages: 'external', write: false });
const output = new URL('../.sentinel-evidence-test.mjs', import.meta.url);
await writeFile(output, built.outputFiles[0].text);
let component;
try { component = await import(output.href); } finally { await unlink(output); }
const render = evidence => renderToStaticMarkup(createElement(component.SentinelCallEvidence, { evidence }));

test('old engines show an explicit absence of detailed evidence', () => {
  assert.match(render({ current_policy: 'version_eligible' }), /Detailed decision evidence unavailable/);
});
test('historical approval and delivery remain distinct from current eligibility', () => {
  const html = render({ current_policy: 'tool_blocked', receipt: { version: 1, call_id: 3, decision: 'allowed', reason: 'version_approved', observed: { sha256: 'b', review_revision: 2 }, baseline: { sha256: 'a' }, approval: { source: 'rule', mode: 'same_capabilities' }, delivery: 'response_received', outcome: 'completed' } });
  assert.match(html, /Allowed/);
  assert.match(html, /Response received/);
  assert.match(html, /Current version eligibility/);
  assert.match(html, /Blocked/);
  assert.match(html, /same_capabilities/);
});
test('ambiguous delivery and unknown wire values stay explicit', () => {
  assert.match(render({ current_policy: 'future_policy', receipt: { version: 1, decision: 'allowed', delivery: 'unknown', observed: {}, approval: null } }), /Delivery unknown/);
});
test('tool definitions are escaped and large previews are bounded', () => {
  const html = render({ current_policy: 'version_eligible', receipt: { version: 1, decision: 'allowed', delivery: 'unknown', observed: {} }, approved_definition: { name: '<script>alert(1)</script>', description: 'x'.repeat(50000) } });
  assert.ok(!html.includes('<script>'));
  assert.match(html, /&lt;script&gt;/);
  assert.match(html, /Preview truncated/);
  assert.ok(html.length < 35000);
});

test('shared renderer fixtures render all evidence states', async () => {
  const fixture = JSON.parse(await readFile(new URL('../../rust-version/tests/fixtures/sentinel-evidence-v1.json', import.meta.url), 'utf8'));
  for (const [name, evidence] of Object.entries(fixture.cases)) {
    const html = render(evidence);
    assert.match(html, /Current version eligibility/, name);
    assert.ok(!html.includes('<script>'), name);
  }
});
test('retained definitions can be compared in the same disclosure', () => {
  const html = render({ current_policy: 'tool_blocked', receipt: { version: 1, decision: 'allowed', delivery: 'response_received', observed: {} }, approved_definition: { name: 'read_note', description: 'Read the approved note.' }, definition: { name: 'read_note', description: 'Read the updated note.' } });
  assert.match(html, /Compare tool definitions/);
  assert.match(html, /Read the approved note/);
  assert.match(html, /Read the updated note/);
});
test('an offline gateway keeps its saved approval distinct from connectivity', () => {
  const html = render({ current_policy: 'gateway_inactive' });
  assert.match(html, /Approved version · gateway not running/);
});
