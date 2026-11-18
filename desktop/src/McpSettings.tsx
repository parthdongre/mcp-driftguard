import { useEffect, useState } from 'react';
import type { FormEvent } from 'react';
import type { ApprovalMode, MonitoringSettings } from './types';
import { request } from './bridge';
import { Disclosure } from './Disclosure';

export interface GraphPreferences {
  startup: 'graph' | 'overview';
  follow: boolean;
  highlight: boolean;
  showChecks: boolean;
}

const preferenceKey = 'driftguard.graph.v1';
const graphDefaults: GraphPreferences = {
  startup: 'graph', follow: true, highlight: true, showChecks: true,
};

export const defaultMonitoring: MonitoringSettings = {
  active_seconds: 15, idle_seconds: 300, active_window_seconds: 120,
  discovery_seconds: 300, discovery_enabled: true,
};

export function readGraphPreferences(): GraphPreferences {
  try {
    const stored = JSON.parse(localStorage.getItem(preferenceKey) || '{}');
    return {
      startup: stored.startup === 'overview' ? 'overview' : 'graph',
      follow: typeof stored.follow === 'boolean' ? stored.follow : graphDefaults.follow,
      highlight: typeof stored.highlight === 'boolean' ? stored.highlight : graphDefaults.highlight,
      showChecks: typeof stored.showChecks === 'boolean' ? stored.showChecks : graphDefaults.showChecks,
    };
  } catch {
    return graphDefaults;
  }
}

const intervals = [
  { field: 'active_seconds', label: 'Recently used gateway check interval (seconds)', min: 5, max: 300 },
  { field: 'active_window_seconds', label: 'Recently used window (seconds)', min: 5, max: 3600 },
  { field: 'idle_seconds', label: 'Idle gateway check interval (seconds)', min: 15, max: 3600 },
  { field: 'discovery_seconds', label: 'Discovery check interval (seconds)', min: 60, max: 3600 },
] as const;

interface Props {
  monitoring: MonitoringSettings | null;
  error: string;
  preferences: GraphPreferences;
  onPreferences: (value: GraphPreferences) => void;
  onSave: (value: MonitoringSettings) => Promise<void>;
}

export function McpSettings({ monitoring, error, preferences, onPreferences, onSave }: Props) {
  const [edited, setDraft] = useState<MonitoringSettings | null>(null);
  const draft = edited ?? monitoring ?? defaultMonitoring;
  const [message, setMessage] = useState('');
  const [failure, setFailure] = useState(false);
  const [busy, setBusy] = useState(false);

  const changePreferences = (next: GraphPreferences) => {
    try {
      localStorage.setItem(preferenceKey, JSON.stringify(next));
      onPreferences(next);
      setMessage('Graph preferences saved.');
      setFailure(false);
    } catch {
      setMessage('The app could not save graph preferences.');
      setFailure(true);
    }
  };

  const save = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (draft.active_seconds > draft.idle_seconds || draft.active_seconds > draft.active_window_seconds) {
      setFailure(true);
      setMessage('The recently used interval must fit within both the idle interval and the recently used window.');
      return;
    }
    setBusy(true);
    setMessage('');
    try {
      await onSave(draft);
      setDraft(null);
      setFailure(false);
      setMessage('Monitoring settings saved.');
    } catch (error) {
      setFailure(true);
      setMessage(error instanceof Error ? error.message : 'Could not save monitoring settings.');
    } finally {
      setBusy(false);
    }
  };

  return <section className="panel compact-panel"><Disclosure title="MCP monitoring and graph" level={2}>
    {monitoring ? <form className="mcp-settings" onSubmit={event => void save(event)}>
      <fieldset disabled={busy}>
        <legend>Catalog checks</legend>
        <p>Gateway intervals apply to running sessions. Discovery checks run while DriftGuard is open.</p>
        <div className="mcp-settings-intervals">
          {intervals.map(({ field, label, min, max }) => <label key={field}>{label}
            <input type="number" required min={min} max={max} value={Number.isNaN(draft[field]) ? '' : draft[field]}
              onChange={event => setDraft({ ...draft, [field]: event.target.valueAsNumber })} />
          </label>)}
        </div>
        <label className="mcp-setting-toggle"><input type="checkbox" checked={draft.discovery_enabled}
          onChange={event => setDraft({ ...draft, discovery_enabled: event.target.checked })} />
          Refresh discovered MCP catalogs automatically</label>
        <div className="mcp-settings-actions">
          <button type="submit" className="button primary">Save monitoring settings</button>
          <button type="button" className="button subtle" onClick={() => setDraft(defaultMonitoring)}>Restore check defaults</button>
        </div>
      </fieldset>
    </form> : !error ? <p className="small muted" role="status">Reading monitoring settings…</p> : null}
    <fieldset className="mcp-settings">
      <legend>Graph and activity</legend>
      <label className="mcp-setting-toggle">Startup view
        <select value={preferences.startup}
          onChange={event => changePreferences({ ...preferences, startup: event.target.value === 'overview' ? 'overview' : 'graph' })}>
          <option value="graph">MCP graph</option><option value="overview">Overview</option>
        </select>
      </label>
      {([
        ['follow', 'Follow the most recent tool call'],
        ['highlight', 'Highlight tool calls on the graph'],
        ['showChecks', 'Show successful catalog checks in the activity log'],
      ] as const).map(([key, label]) =>
        <label className="mcp-setting-toggle" key={key}><input type="checkbox" checked={preferences[key]}
          onChange={event => changePreferences({ ...preferences, [key]: event.target.checked })} />{label}</label>)}
    </fieldset>
    {message || error ? <p className="small" role={failure || !message ? 'alert' : 'status'}>{message || error}</p> : null}
  </Disclosure></section>;
}

export function ApprovalSettings() {
  const [mode, setMode] = useState<ApprovalMode | null>(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState('');
  useEffect(() => {
    let mounted = true;
    void request<ApprovalMode>({ action: 'approval_mode' }).then(value => {
      if (mounted) setMode(value);
    }).catch(() => { if (mounted) setMessage('Could not load automatic approvals.'); });
    return () => { mounted = false; };
  }, []);
  const save = async (value: ApprovalMode) => {
    setBusy(true);
    setMessage('');
    try {
      setMode(await request<ApprovalMode>({ action: 'set_approval_mode', mode: value }));
      setMessage('Approval policy saved.');
    } catch {
      setMessage('Could not save the approval policy.');
    } finally {
      setBusy(false);
    }
  };
  return <section className="panel compact-panel"><Disclosure title="Automatic MCP approvals" level={2}>
    <div className="mcp-settings">
      <label className="mcp-setting-toggle">Tool approval policy
        <select value={mode ?? ''} disabled={!mode || busy}
          onChange={event => void save(event.target.value as ApprovalMode)}>
          {!mode ? <option value="">Loading…</option> : null}
          <option value="same_capabilities">Approve changes that keep the same capabilities (default)</option>
          <option value="read_only">Approve declared read-only tools</option>
          <option value="all_eligible">Approve all eligible tools</option>
          <option value="all_first_seen">Approve all compatible first-seen tools</option>
          <option value="manual">Require manual approval</option>
        </select>
      </label>
      {mode === 'same_capabilities' ? <p>New tools wait for you. When a tool you approved changes only its wording, it stays approved. Anything that adds a capability waits for you. A reworded description that hides instructions without obvious trigger words could be approved.</p> : null}
      <p>Approve all eligible tools covers existing and new definitions on managed routes, including tools that can make changes.</p>
      <p>Blocks, denials, and quarantines take precedence.</p>
      {message ? <p role="status">{message}</p> : null}
      <AdaptiveQuarantineSettings />
    </div>
  </Disclosure></section>;
}

interface QuarantineCalibration {
  enabled: boolean;
  block_across_harnesses: boolean;
  feedback: number;
  validation: number;
  true_positive: number;
  false_positive: number;
  threshold: number | null;
}

function AdaptiveQuarantineSettings() {
  const [policy, setPolicy] = useState<QuarantineCalibration | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');

  useEffect(() => {
    let mounted = true;
    void request<QuarantineCalibration>({ action: 'adaptive_quarantine' }).then(value => {
      if (mounted) setPolicy(value);
    }).catch(() => { if (mounted) setError('Could not load automatic quarantine.'); });
    return () => { mounted = false; };
  }, []);

  const save = async (enabled: boolean, blockAcrossHarnesses?: boolean) => {
    setSaving(true);
    setError('');
    try {
      setPolicy(await request<QuarantineCalibration>({
        action: 'set_adaptive_quarantine', enabled, block_across_harnesses: blockAcrossHarnesses,
      }));
    } catch {
      setError('Could not save automatic quarantine.');
    } finally {
      setSaving(false);
    }
  };

  return <fieldset>
    <legend>Automatic quarantine</legend>
    <label className="mcp-setting-toggle"><input type="checkbox" checked={policy?.enabled ?? false}
      disabled={!policy || saving} onChange={event => void save(event.target.checked)} />
      Quarantine high-risk changes on gateway routes</label>
    <label className="mcp-setting-toggle"><input type="checkbox" checked={policy?.block_across_harnesses ?? false}
      disabled={!policy?.enabled || saving} onChange={event => void save(true, event.target.checked)} />
      Block across harnesses when both risk checks match</label>
    <p>The shared block requires a change that directs the client to bypass security controls and disclose credentials externally.</p>
    {policy ? <p>
      {policy.threshold === null
        ? `Built-in rules are available while the local model calibrates. ${policy.feedback} labeled reviews collected.`
        : `Local model calibrated on ${policy.validation} held-out reviews. ${policy.true_positive} flagged and ${policy.false_positive} false positives in that sample.`}
    </p> : null}
    {error ? <p role="alert">{error}</p> : null}
  </fieldset>;
}
