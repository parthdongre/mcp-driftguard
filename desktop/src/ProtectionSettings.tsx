import { useCallback, useEffect, useState } from 'react';
import { request } from './bridge';
import { Disclosure } from './Disclosure';
import { buildRuleRequest, describeRule, emptyRuleForm, ruleKindLabel } from './rule-utils';
import type { RuleForm } from './rule-utils';
import type { ArgumentRule, AskMode, AuditStatus, OutputMode, RuleKind } from './types';

const message = (failure: unknown, fallback: string) => failure instanceof Error ? failure.message : fallback;

function AskSettings() {
  const [settings, setSettings] = useState<{ mode: AskMode; timeout_seconds: number } | null>(null);
  const [status, setStatus] = useState('');
  useEffect(() => { void request<{ mode: AskMode; timeout_seconds: number }>({ action: 'ask_settings' }).then(setSettings).catch(() => setStatus('Could not load these settings.')); }, []);
  const save = async (mode: AskMode, timeout: number) => {
    const previous = settings;
    setStatus('');
    // Show the choice at once. If saving fails the control goes back to what is stored.
    setSettings({ mode, timeout_seconds: timeout });
    try { setSettings(await request({ action: 'set_ask_settings', mode, timeout_seconds: timeout })); setStatus('Saved.'); }
    catch (failure) { setSettings(previous); setStatus(message(failure, 'Could not save.')); }
  };
  return <fieldset><legend>Ask before a call runs</legend>
    <label className="mcp-setting-toggle">When to ask
      <select value={settings?.mode ?? ''} disabled={!settings} onChange={event => void save(event.target.value as AskMode, settings?.timeout_seconds ?? 45)}>
        {!settings ? <option value="">Loading…</option> : null}
        <option value="off">Never, except where a rule says so</option>
        <option value="risky">Tools that can change things or do not say they are read-only</option>
        <option value="all">Every call</option>
      </select></label>
    <label className="mcp-setting-toggle">Seconds to wait for an answer
      <input type="number" min={5} max={300} value={settings?.timeout_seconds ?? 45} disabled={!settings}
        onChange={event => setSettings(current => current && { ...current, timeout_seconds: Number(event.target.value) })}
        onBlur={() => settings && void save(settings.mode, settings.timeout_seconds)} /></label>
    <p>A call nobody answers is denied. You can allow it once, for this session, or for this exact version of the tool.</p>
    {status ? <p role="status">{status}</p> : null}
  </fieldset>;
}

function OutputSettings() {
  const [mode, setMode] = useState<OutputMode | null>(null);
  const [status, setStatus] = useState('');
  useEffect(() => { void request<{ mode: OutputMode }>({ action: 'output_mode' }).then(value => setMode(value.mode)).catch(() => setStatus('Could not load these settings.')); }, []);
  const save = async (next: OutputMode) => {
    const previous = mode;
    setStatus('');
    setMode(next);
    try { setMode((await request<{ mode: OutputMode }>({ action: 'set_output_mode', mode: next })).mode); setStatus('Saved.'); }
    catch (failure) { setMode(previous); setStatus(message(failure, 'Could not save.')); }
  };
  return <fieldset><legend>Tool results</legend>
    <label className="mcp-setting-toggle">When a result reads like instructions to the assistant
      <select value={mode ?? ''} disabled={!mode} onChange={event => void save(event.target.value as OutputMode)}>
        {!mode ? <option value="">Loading…</option> : null}
        <option value="label">Add a warning in front of it</option>
        <option value="block">Withhold the result</option>
        <option value="off">Pass it through unchanged</option>
      </select></label>
    <p>Hidden characters that can carry concealed instructions are always removed unless this is off. This is a keyword check, so a cleverly worded instruction can still get through.</p>
    {status ? <p role="status">{status}</p> : null}
  </fieldset>;
}

function Rules() {
  const [rules, setRules] = useState<ArgumentRule[] | null>(null);
  const [form, setForm] = useState<RuleForm>(emptyRuleForm);
  const [status, setStatus] = useState('');
  const [failed, setFailed] = useState(false);
  const load = useCallback(() => request<ArgumentRule[]>({ action: 'argument_rules' }).then(setRules).catch(() => { setFailed(true); setStatus('Could not load the rules.'); }), []);
  useEffect(() => { void load(); }, [load]);
  const field = (key: keyof RuleForm) => ({ value: form[key], onChange: (event: { target: { value: string } }) => setForm(current => ({ ...current, [key]: event.target.value })) });
  const add = async () => {
    setStatus(''); setFailed(false);
    try { await request(buildRuleRequest(form)); setForm(current => ({ ...emptyRuleForm, kind: current.kind })); setStatus('Rule added.'); await load(); }
    catch (failure) { setFailed(true); setStatus(message(failure, 'Could not add the rule.')); }
  };
  const remove = async (rule: ArgumentRule) => {
    setStatus(''); setFailed(false);
    try { await request({ action: 'remove_argument_rule', id: rule.id }); await load(); setStatus('Rule removed.'); }
    catch (failure) { setFailed(true); setStatus(message(failure, 'Could not remove the rule.')); }
  };
  const folders = form.kind === 'path_prefix'; const sites = form.kind === 'url_host';
  return <fieldset><legend>Rules for tool arguments</legend>
    {rules === null ? <p>Loading…</p> : rules.length ? <ul className="rule-list">{rules.map(rule => <li key={rule.id}>
      <span>{describeRule(rule)}</span>
      <button className="button subtle" onClick={() => void remove(rule)} aria-label={`Remove rule: ${describeRule(rule)}`}>Remove</button></li>)}</ul>
      : <p>No rules yet. Without a rule, DriftGuard does not limit what a tool may touch.</p>}
    <div className="rule-form">
      <label className="mcp-setting-toggle">Rule type
        <select value={form.kind} onChange={event => setForm(current => ({ ...current, kind: event.target.value as RuleKind }))}>
          {(Object.keys(ruleKindLabel) as RuleKind[]).map(kind => <option key={kind} value={kind}>{ruleKindLabel[kind]}</option>)}
        </select></label>
      <label className="mcp-setting-toggle">Server (or *)<input {...field('server')} placeholder="files" /></label>
      <label className="mcp-setting-toggle">Tool (or *)<input {...field('tool')} placeholder="read_file" /></label>
      {folders || sites ? <>
        <label className="mcp-setting-toggle">Argument to check<input {...field('arg')} placeholder={folders ? 'path' : 'url'} /></label>
        <label className="mcp-setting-toggle">{folders ? 'Allowed folders, one per line' : 'Allowed websites, one per line'}
          <textarea rows={3} {...field('allow')} placeholder={folders ? '/Users/me/projects' : 'docs.example.com'} /></label></> : null}
      {form.kind === 'max_calls' ? <>
        <label className="mcp-setting-toggle">Most calls<input type="number" {...field('max')} /></label>
        <label className="mcp-setting-toggle">Within this many seconds<input type="number" {...field('window')} /></label></> : null}
      <button className="button primary" onClick={() => void add()}>Add rule</button>
    </div>
    <p>Folder rules follow links and “..” to the real location. A path that cannot be checked is refused. A rule that names a tool also applies to the same tool through every AI app.</p>
    {status ? <p role={failed ? 'alert' : 'status'}>{status}</p> : null}
  </fieldset>;
}

function AuditCheck() {
  const [result, setResult] = useState<AuditStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const verify = async () => {
    setBusy(true); setError('');
    try { setResult(await request<AuditStatus>({ action: 'verify_audit' })); }
    catch (failure) { setError(message(failure, 'Could not check the log.')); }
    finally { setBusy(false); }
  };
  return <fieldset><legend>Activity log integrity</legend>
    <p>Each event is chained to the one before it, so editing or removing an older event can be detected.</p>
    <button className="button subtle" disabled={busy} onClick={() => void verify()}>Check the log</button>
    {result?.ok ? <p role="status">The log is intact: {result.chained} chained events{result.before_chain_started ? `, plus ${result.before_chain_started} from before chaining began` : ''}. Head <code>{result.head?.slice(0, 16) ?? 'none'}</code>. Keep this value elsewhere to also detect removal of the newest events.</p> : null}
    {result && !result.ok ? <p role="alert">The log does not match its chain ({result.reason?.replaceAll('_', ' ')}{result.first_bad_event ? `, first at event ${result.first_bad_event}` : ''}). Someone or something changed it.</p> : null}
    {error ? <p role="alert">{error}</p> : null}
  </fieldset>;
}

export function ProtectionSettings() {
  return <section className="panel compact-panel"><Disclosure title="Call protection" level={2}>
    <div className="mcp-settings protection-settings"><AskSettings /><Rules /><OutputSettings /><AuditCheck /></div>
  </Disclosure></section>;
}
