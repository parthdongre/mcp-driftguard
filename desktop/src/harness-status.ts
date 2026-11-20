import type { EnforcementStatus, GraphRoute } from './types';

// Routed: this app's gateway route is running, so its tool calls pass through DriftGuard.
// Paused: the user stopped the server on a route.
// Not running: the app has a gateway entry, but no gateway process is currently active.
// Monitored: the app's tool definitions are observed, but no gateway routes its calls.
export type AppState = 'routed' | 'paused' | 'not_running' | 'monitored';

export interface AppStatus {
  id: string;
  label: string;
  state: AppState;
  servers: number;
}

const rank: Record<AppState, number> = { routed: 3, paused: 2, not_running: 1, monitored: 0 };

export function appStatusLabel(state: AppState): string {
  return {
    routed: 'Routed',
    paused: 'Paused',
    not_running: 'Gateway not running',
    monitored: 'Monitored only',
  }[state];
}

// Groups graph routes by AI app. Routes without a client, such as imported
// definition sets, are not AI apps and are left out.
export function appStatuses(routes: GraphRoute[]): AppStatus[] {
  const apps = new Map<string, { status: AppStatus; servers: Set<string> }>();
  for (const route of routes) {
    if (!route.client_id) continue;
    const state: AppState = route.kind === 'gateway'
      ? route.stopped ? 'paused' : route.active ? 'routed' : 'not_running'
      : 'monitored';
    const existing = apps.get(route.client_id);
    const entry = existing ?? {
      status: { id: route.client_id, label: route.client_label ?? route.client_id, state, servers: 0 },
      servers: new Set<string>(),
    };
    if (rank[state] > rank[entry.status.state]) entry.status.state = state;
    entry.servers.add(route.server_id);
    entry.status.servers = entry.servers.size;
    apps.set(route.client_id, entry);
  }
  return [...apps.values()]
    .map(entry => entry.status)
    .sort((a, b) => a.label.localeCompare(b.label));
}

// Names of the apps a system policy restricts to the DriftGuard gateway.
export function enforcedApps(status: EnforcementStatus | null): string[] {
  if (!status) return [];
  return [
    status.codex?.installed ? 'Codex' : null,
    status.claude_code?.installed ? 'Claude Code' : null,
  ].filter((name): name is string => name !== null);
}
export const GATEWAY_COMMANDS = '/Library/DriftGuard/manager/driftguard-setup';
