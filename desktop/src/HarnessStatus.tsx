import { useMemo } from 'react';
import { appStatusLabel, appStatuses, type AppState } from './harness-status';
import type { GraphRoute } from './types';

const tone: Record<AppState, string> = {
  routed: 'positive',
  paused: '',
  not_running: 'warning',
  monitored: '',
};

export function HarnessStatus({ routes, onSetup }: { routes: GraphRoute[] | null; onSetup: () => void }) {
  const apps = useMemo(() => appStatuses(routes ?? []), [routes]);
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
    </section>
  );
}
