import { useEffect, useMemo, useState } from 'react';
import { request } from './bridge';
import { appStatusLabel, appStatuses, enforcedApps, GATEWAY_COMMANDS, type AppState } from './harness-status';
import type { EnforcementStatus, GraphRoute } from './types';

const tone: Record<AppState, string> = {
  routed: 'positive',
  paused: '',
  not_running: 'warning',
  monitored: '',
};

export function HarnessStatus({ routes, onSetup }: { routes: GraphRoute[] | null; onSetup: () => void }) {
  const apps = useMemo(() => appStatuses(routes ?? []), [routes]);
  const [enforcement, setEnforcement] = useState<EnforcementStatus | null>(null);
  useEffect(() => {
    let current = true;
    // A missing policy, or a bridge that cannot answer, simply hides this section.
    void request<EnforcementStatus>({ action: 'enforcement_status' }).then(
      status => { if (current) setEnforcement(status); },
      () => { if (current) setEnforcement(null); },
    );
    return () => { current = false; };
  }, []);
  const enforced = enforcedApps(enforcement);
  return (
    <section className="panel harness-status" aria-labelledby="harness-status-heading">
      <div className="section-heading">
        <h2 id="harness-status-heading">AI apps</h2>
        <button className="text-button" onClick={onSetup}>Set up an app</button>
      </div>
      {apps.length ? (
        <ul className="harness-status-list">
          {apps.map(app => (
            <li key={app.id}>
              <strong>{app.label}</strong>
              <span className={`badge ${tone[app.state]}`}>{appStatusLabel(app.state)}</span>
              <span className="small muted">{app.servers} {app.servers === 1 ? 'server' : 'servers'}</span>
            </li>
          ))}
        </ul>
      ) : (
        <div className="inline-empty"><h3>No AI app is connected yet</h3></div>
      )}
      <p className="small muted">
        Routed means this app's configured servers send calls through DriftGuard. A server the app still
        configures directly, outside DriftGuard, is not checked.
      </p>
      {enforced.length ? (
        <div className="enforcement-note" role="region" aria-label="System enforcement">
          <h3>System enforcement</h3>
          <p>
            <strong>{enforced.join(' and ')}</strong> {enforced.length === 1 ? 'is' : 'are'} restricted by a system policy to the
            DriftGuard gateway service, which keeps its own approvals.
          </p>
          <p className="small muted">
            Approving or blocking a tool in this app does not change what {enforced.join(' and ')} can use.
            In Terminal, list service tools with <code>sudo {GATEWAY_COMMANDS} tools</code> and review one
            with <code>sudo {GATEWAY_COMMANDS} review SERVER TOOL</code>. Then use
            {' '}<code>sudo {GATEWAY_COMMANDS} approve SERVER TOOL --expected-sha256 HASH --expected-revision REVISION</code>
            {' '}or <code>sudo {GATEWAY_COMMANDS} block SERVER TOOL</code>.
          </p>
        </div>
      ) : null}
    </section>
  );
}
