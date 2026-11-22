import type { ToolRecord } from './types';

type ToolSource = Pick<ToolRecord, 'server_id' | 'connection'>;

export const catalogSource = ({ server_id, connection }: ToolSource): string =>
  connection ? JSON.stringify([server_id, connection.id]) : server_id;

export function catalogLabel(tool: ToolSource, sources: Map<string, string>): string {
  const supplied = tool.connection?.label || sources.get(tool.server_id);
  const route = /^gateway:([^:]+):(.+)$/.exec(tool.server_id);
  if (route) {
    const [, client, server] = route;
    const clientLabel = ({ codex: 'Codex', claude: 'Claude Code', cursor: 'Cursor',
      direct: 'Direct MCP client' } as Record<string, string>)[client] ?? client;
    const label = supplied && supplied !== tool.server_id ? supplied : `${server} · ${clientLabel}`;
    return `${label} · Local gateway`;
  }
  const label = supplied || tool.server_id;
  return tool.server_id.startsWith('harness:') ? `${label} · Catalog only` : label;
}

export function groupCatalog<T extends ToolSource>(tools: T[], sources: Map<string, string>) {
  const groups = new Map<string, { id: string; label: string; tools: T[] }>();
  for (const tool of tools) {
    const id = catalogSource(tool);
    const group = groups.get(id);
    if (group) group.tools.push(tool);
    else groups.set(id, { id, label: catalogLabel(tool, sources), tools: [tool] });
  }
  return [...groups.values()].sort((a, b) => a.label.localeCompare(b.label) || a.id.localeCompare(b.id));
}
