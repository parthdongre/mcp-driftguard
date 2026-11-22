import { useEffect, useMemo, useRef, useState } from 'react';
import type { CSSProperties, PointerEvent, RefObject } from 'react';
import type { GraphRoute, ToolRecord } from './types';
import type { SentinelCall } from './Sentinel';
import type { GraphPreferences } from './McpSettings';
import { gatewayState } from './GatewayServers';
import { formatTime } from './review-utils';
import { statusLabel } from './bridge';
import { Icon } from './Icon';
import './connection-graph.css';

interface Props {
  calls: SentinelCall[];
  preferences: GraphPreferences;
  routes: GraphRoute[] | null;
  tools: ToolRecord[];
  sources: Map<string, string>;
  loading: boolean;
  error: string;
  demo: boolean;
  native: boolean;
  onConnect: () => void;
  onInspectRoute: (route: GraphRoute) => void;
  onDemo: () => void;
  searchRef: RefObject<HTMLInputElement | null>;
  onActivity: (call: SentinelCall) => void;
  onReview: (source: string, tool: string) => void;
}

const routeLabel = (route: GraphRoute) =>
  route.client_label || route.client_id || (route.kind === 'review' ? 'Review only' : 'Gateway');
function connectorRoutes(route: GraphRoute): GraphRoute[] {
  if (!route.tools.some(tool => tool.connection)) return [route];
  const groups = new Map<string, GraphRoute>();
  for (const tool of route.tools) {
    const id = tool.connection?.id ?? '';
    let group = groups.get(id);
    if (!group) {
      group = { ...route, connection: tool.connection, server_id: tool.connection?.label ?? route.server_id, tools: [] };
      groups.set(id, group);
    }
    group.tools.push(tool);
  }
  return [...groups.values()].sort((a, b) => a.server_id.localeCompare(b.server_id));
}

function reviewRoutes(tools: ToolRecord[], sources: Map<string, string>): GraphRoute[] {
  const routes = new Map<string, GraphRoute>();
  for (const tool of tools) {
    let route = routes.get(tool.server_id);
    if (!route) {
      route = {
        source_id: tool.server_id, server_id: sources.get(tool.server_id) || tool.server_id,
        kind: 'review', client_id: null, client_label: null, active: false, tools: [],
      };
      routes.set(tool.server_id, route);
    }
    route.tools.push({ tool_name: tool.tool_name, status: tool.blocked ? 'blocked' : tool.status,
      version_count: null, connection: tool.connection });
  }
  return [...routes.values()];
}

type Point = { x: number; y: number };
type Kind = 'harness' | 'gateway' | 'server';
type Tone = 'approved' | 'pending' | 'blocked' | 'neutral';
type Node = Point & { id: string; label: string; kind: Kind; routes: GraphRoute[]; tone: Tone };
type Edge = { from: Node; to: Node; dashed: boolean };

const GATEWAY_ID = 'gateway';

function routeStatus(routes: GraphRoute[]): { label: string; tone: Tone } {
  if (routes.every(route => route.kind === 'review')) return { label: 'Catalog only', tone: 'neutral' };
  if (routes.every(route => route.stopped)) return { label: 'Stopped', tone: 'blocked' };
  const states = routes.flatMap(route => route.tools.map(tool => tool.status));
  if (states.length && states.every(state => ['blocked', 'denied', 'quarantined'].includes(state))) {
    return { label: 'Restricted', tone: 'blocked' };
  }
  if (states.some(state => ['pending', 'unreviewed', 'review_required'].includes(state))) {
    return { label: 'Needs review', tone: 'pending' };
  }
  if (states.length && states.every(state => state === 'approved') && routes.every(route => route.active && !route.stopped)) {
    return { label: 'Approved', tone: 'approved' };
  }
  if (states.some(state => ['blocked', 'denied', 'quarantined'].includes(state)) || routes.some(route => route.stopped)) {
    return { label: 'Mixed access', tone: 'pending' };
  }
  return { label: routes.some(route => route.active) ? 'Connected' : 'Configured', tone: 'neutral' };
}

function topology(routes: GraphRoute[], compact: boolean) {
  const clients = new Map<string, Node>();
  const servers = new Map<string, Node>();
  const edges: Edge[] = [];
  const managed = routes.filter(route => route.kind === 'gateway');
  const gateway: Node | undefined = managed.length ? {
    id: GATEWAY_ID, label: 'DriftGuard Gateway', kind: 'gateway', routes: managed,
    x: 0, y: 0, tone: 'approved',
  } : undefined;
  const append = (group: Map<string, Node>, id: string, label: string, route: GraphRoute, kind: Kind) => {
    let node = group.get(id);
    if (!node) {
      node = { id, label, kind, routes: [], x: 0, y: 0, tone: 'neutral' };
      group.set(id, node);
    }
    node.routes.push(route);
    return node;
  };
  const linked = new Set<string>();
  const connect = (from: Node, to: Node, dashed = false) => {
    const key = JSON.stringify([from.id, to.id]);
    if (linked.has(key)) return;
    linked.add(key);
    edges.push({ from, to, dashed });
  };
  for (const route of routes) {
    const client = append(clients, JSON.stringify(['client', route.client_id ?? routeLabel(route)]),
      routeLabel(route), route, 'harness');
    const server = append(servers, JSON.stringify(['server', route.kind, route.server_id, route.connection?.id]),
      route.server_id, route, 'server');
    if (route.kind === 'gateway' && gateway) {
      connect(client, gateway);
      connect(gateway, server);
    } else {
      connect(client, server, true);
    }
  }
  // Reserve the center for clients and the gateway. Place larger clusters first
  // so a large catalog cannot push its smaller neighbors into a column.
  const groups = [...servers.values()].map(server => ({
    server,
    count: server.routes.reduce((count, route) => count + route.tools.length, 0),
  })).sort((left, right) => right.count - left.count || left.server.id.localeCompare(right.server.id));
  const hubs = [...clients.values()];
  const hubRadius = hubs.length > 1 ? Math.max(95, hubs.length * 30) : 90;
  hubs.forEach((node, index) => {
    const bearing = index * 2 * Math.PI / hubs.length - Math.PI / 2;
    node.x = Math.cos(bearing) * hubRadius;
    node.y = Math.sin(bearing) * hubRadius;
  });
  if (gateway) { gateway.x = 0; gateway.y = 0; }

  const goldenAngle = Math.PI * (3 - Math.sqrt(5));
  const palette = ['#627fc3', '#9777bd', '#578c8b', '#99885a', '#698294', '#8e6d9f'];
  const aspect = compact ? .85 : 1.38;
  const occupied = [{ x: 0, y: 0, radius: hubRadius + 50 }];
  const clusters = groups.map(({ server, count }, index) => {
    server.tone = routeStatus(server.routes).tone;
    const radius = Math.max(70, 26 + Math.sqrt(count) * 14);
    for (let step = 1; ; step++) {
      const bearing = step * goldenAngle + index * .09;
      const distance = 30 * Math.sqrt(step);
      server.x = Math.cos(bearing) * distance * aspect;
      server.y = Math.sin(bearing) * distance;
      if (occupied.every(other => Math.hypot(server.x - other.x, server.y - other.y) >
        other.radius + radius + 16)) break;
    }
    occupied.push({ x: server.x, y: server.y, radius });
    const stars = Array.from({ length: count }, (_, tool) => {
      const bearing = (tool + index) * goldenAngle + .19 * Math.sin(tool * 12.99);
      const spread = .94 + .1 * Math.sin(tool * 7.31 + index);
      const distance = radius * (.3 + .64 * Math.sqrt((tool + .5) / count)) * spread;
      const x = Math.cos(bearing) * distance;
      const y = Math.sin(bearing) * distance * (.77 + .14 * Math.cos(bearing * 3));
      return { x, y };
    });
    return { server, radius, stars, color: palette[index % palette.length] };
  });
  const left = Math.min(...occupied.map(point => point.x - point.radius)) - 38;
  const right = Math.max(...occupied.map(point => point.x + point.radius)) + 38;
  const top = Math.min(...occupied.map(point => point.y - point.radius)) - 30;
  const bottom = Math.max(...occupied.map(point => point.y + point.radius)) + 30;
  const width = right - left;
  const height = bottom - top;
  const nodes = [...hubs, ...(gateway ? [gateway] : []), ...servers.values()];
  for (const node of nodes) { node.x -= left; node.y -= top; }
  return { width, height, clusters, edges, nodes };
}

const edgeColor: Record<Tone | 'gateway', string> = {
  approved: '#628363', pending: '#ac793a', blocked: '#b9545a', neutral: '#8491a7', gateway: '#6b88c1',
};

function GraphEdges({ map, selected, matching }: {
  map: ReturnType<typeof topology>;
  selected: Node | undefined;
  matching: Set<string> | null;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const element = canvas.current;
    const context = element?.getContext('2d');
    if (!element || !context) return;
    const ratio = Math.min(window.devicePixelRatio || 1, 2, 4096 / Math.max(map.width, map.height));
    element.width = Math.ceil(map.width * ratio);
    element.height = Math.ceil(map.height * ratio);
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    for (const { server, radius, stars, color } of map.clusters) {
      const dimmed = matching && !matching.has(server.id);
      context.save();
      context.translate(server.x, server.y);
      context.globalAlpha = dimmed ? .3 : 1;
      const glow = context.createRadialGradient(0, 0, 0, 0, 0, radius * 1.28);
      glow.addColorStop(0, color + '42');
      glow.addColorStop(.56, color + '1f');
      glow.addColorStop(1, color + '00');
      context.fillStyle = glow;
      context.fillRect(-radius * 1.28, -radius * 1.28, radius * 2.56, radius * 2.56);
      context.strokeStyle = color + '90';
      context.fillStyle = color;
      context.lineWidth = 1.2;
      context.beginPath();
      for (let index = 0; index < stars.length; index++) {
        const star = stars[index];
        let closest = { x: 0, y: 0 };
        let distance = Math.hypot(star.x, star.y);
        for (let neighbor = Math.max(0, index - 13); neighbor < index; neighbor++) {
          const candidate = stars[neighbor];
          const separation = Math.hypot(star.x - candidate.x, star.y - candidate.y);
          if (separation < distance) { closest = candidate; distance = separation; }
        }
        context.moveTo(closest.x, closest.y);
        context.lineTo(star.x, star.y);
      }
      context.stroke();
      context.beginPath();
      for (const star of stars) {
        context.moveTo(star.x + 2.7, star.y);
        context.arc(star.x, star.y, 2.7, 0, 2 * Math.PI);
      }
      context.fill();
      context.restore();
    }
    for (const { from, to, dashed } of map.edges) {
      const related = selected && (from.id === selected.id || to.id === selected.id ||
        (to.kind === 'gateway' && from.routes.some(route => selected.routes.includes(route))));
      const visible = !matching || matching.has(from.id) || matching.has(to.id);
      const tone = to.kind === 'server' ? to.tone : 'gateway';
      const dx = to.x - from.x;
      const dy = to.y - from.y;
      const bend = Math.min(36, Math.hypot(dx, dy) * .1);
      const bearing = Math.atan2(dy, dx);
      context.strokeStyle = edgeColor[tone];
      context.globalAlpha = related && visible ? .88 : dashed ? .1 : .24;
      context.lineWidth = related ? 2.5 : 1.4;
      context.setLineDash(dashed ? [6, 8] : []);
      context.beginPath();
      context.moveTo(from.x, from.y);
      context.quadraticCurveTo(from.x + dx / 2 - Math.sin(bearing) * bend,
        from.y + dy / 2 + Math.cos(bearing) * bend, to.x, to.y);
      context.stroke();
    }
  }, [map, matching, selected]);
  return <canvas ref={canvas} className="topology-edges" aria-hidden="true" />;
}

const nodeIcons = { harness: 'overview', gateway: 'shield', server: 'connections' } as const;
const callLabels: Record<SentinelCall['state'], string> = {
  active: 'Call running', completed: 'Call completed', blocked: 'Call blocked',
  failed: 'Call failed', unconfirmed: 'Call unconfirmed',
};

export function ConnectionGraph({ calls, preferences, routes, tools, sources, loading, error, demo, native,
  onConnect, onDemo, onInspectRoute, searchRef, onActivity, onReview }: Props) {
  const graph = useMemo(() => {
    const known = new Set(routes?.map(route => route.source_id));
    return [...(routes ?? []), ...reviewRoutes(tools, sources).filter(route => !known.has(route.source_id))]
      .flatMap(connectorRoutes);
  }, [routes, tools, sources]);
  const [query, setQuery] = useState('');
  const [resultsOpen, setResultsOpen] = useState(false);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [follow, setFollow] = useState(preferences.follow);
  const [size, setSize] = useState<Point>({ x: 0, y: 0 });
  const compact = size.x > 0 && size.x < 590;
  const map = useMemo(() => topology(graph, compact), [graph, compact]);
  const [offset, setOffset] = useState<Point>({ x: 0, y: 0 });
  const [zoom, setZoom] = useState(1);
  const viewport = useRef<HTMLDivElement>(null);
  const drag = useRef<{ start: Point; origin: Point } | null>(null);
  const nextOffset = useRef<Point | null>(null);
  const frame = useRef<number | null>(null);
  const latest = calls.find(call => call.state === 'active') ?? calls[0];
  const recent = latest && (latest.state === 'active' || Date.now() - Date.parse(latest.ended_at ?? latest.started_at) < 15000);
  const followed = follow && preferences.highlight && recent
    ? map.nodes.find(node => node.kind === 'server' && node.routes.some(route => route.source_id === latest.source))
    : undefined;
  const selected = map.nodes.find(node => node.id === selectedId) ?? followed ?? map.nodes.find(node => node.kind === 'server');
  const term = query.trim().toLowerCase();
  const results = useMemo(() => term ? map.nodes.filter(node => node.label.toLowerCase().includes(term)
    || (node.kind === 'server' && node.routes.some(route =>
      route.tools.some(tool => tool.tool_name.toLowerCase().includes(term))))) : [], [map, term]);
  const matching = useMemo(() => term ? new Set(results.map(node => node.id)) : null, [term, results]);
  const fit = Math.max(.04, Math.min(1.35, (size.x - 28) / map.width, (size.y - 24) / map.height));
  const scale = fit * zoom;

  useEffect(() => {
    const element = viewport.current;
    if (!element) return;
    const observer = new ResizeObserver(([entry]) => {
      setSize({ x: entry.contentRect.width, y: entry.contentRect.height });
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [graph.length > 0]);

  useEffect(() => () => {
    if (frame.current !== null) cancelAnimationFrame(frame.current);
  }, []);

  const select = (node: Node, center = false) => {
    setSelectedId(node.id);
    setResultsOpen(false);
    setFollow(false);
    if (center) setOffset({
      x: map.width * scale > size.x ? (map.width / 2 - node.x) * scale : 0,
      y: map.height * scale > size.y ? (map.height / 2 - node.y) * scale : 0,
    });
  };
  const resizeGraph = (next: number) => {
    setZoom(Math.max(.7, Math.min(8, next)));
  };
  const startPan = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0 || (event.target as Element).closest('button')) return;
    drag.current = { start: { x: event.clientX, y: event.clientY }, origin: offset };
    event.currentTarget.setPointerCapture(event.pointerId);
  };
  const movePan = (event: PointerEvent<HTMLDivElement>) => {
    if (!drag.current) return;
    const { start, origin } = drag.current;
    nextOffset.current = { x: origin.x + event.clientX - start.x, y: origin.y + event.clientY - start.y };
    if (frame.current !== null) return;
    frame.current = requestAnimationFrame(() => {
      if (nextOffset.current) setOffset(nextOffset.current);
      frame.current = null;
    });
  };

  const selectedRoutes = selected?.routes ?? [];
  const routeIds = new Set(selectedRoutes.map(route => route.source_id));
  const selectedCalls = calls.filter(call => routeIds.has(call.source)).slice(0, 3);
  const summary = selected?.kind === 'server' ? routeStatus(selectedRoutes) : null;
  const firstRoute = selectedRoutes[0];
  const nodeTools = [...new Map(selectedRoutes.flatMap(route =>
    route.tools.map(tool => [JSON.stringify([route.source_id, tool.tool_name]), {
      ...tool, source: route.source_id,
    }] as const))).values()];
  const toolCount = nodeTools.length;
  const searchTools = term ? nodeTools.filter(tool => tool.tool_name.toLowerCase().includes(term)) : [];
  const visibleTools = (searchTools.length ? searchTools : nodeTools).slice(0, 5);

  return <div className="topology-workspace">
    <section className="panel topology-panel" aria-label="Connection graph">
      <header className="topology-header">
        <div><h1>Graph</h1><p>Clients, routes, MCP servers, and protection status</p></div>
        {graph.length ? <div className="topology-search">
          <label className="search-field"><Icon name="search" size={16} />
            <input ref={searchRef} type="search" aria-label="Search nodes" placeholder="Search nodes, routes, or tools…"
              value={query} onFocus={() => setResultsOpen(true)} onChange={event => {
                setQuery(event.target.value); setResultsOpen(true);
              }} onKeyDown={event => {
                if (event.key === 'Escape') setResultsOpen(false);
                if (event.key === 'Enter' && results[0]) { event.preventDefault(); select(results[0], true); }
              }} /><kbd>⌘K</kbd>
          </label>
          {resultsOpen && term ? <div className="topology-results" aria-label="Matching nodes">
            {results.length ? results.slice(0, 30).map(node =>
              <button type="button" key={node.id} onClick={() => select(node, true)}><Icon name={nodeIcons[node.kind]} size={16} />{node.label}</button>)
              : <p>No matching nodes</p>}
          </div> : null}
        </div> : null}
      </header>
      {error ? <p className="graph-note" role="status">{error}</p> : null}
      {graph.length ? <>
        <div className="topology-canvas">
          <div ref={viewport} className="topology-viewport" role="region" aria-label="MCP topology" tabIndex={0}
            onPointerDown={startPan} onPointerMove={movePan}
            onPointerUp={() => { drag.current = null; }} onPointerCancel={() => { drag.current = null; }}
            onLostPointerCapture={() => { drag.current = null; }}
            onKeyDown={event => {
              if (event.target !== event.currentTarget) return;
              const directions: Record<string, Point> = {
                ArrowLeft: { x: 36, y: 0 }, ArrowRight: { x: -36, y: 0 },
                ArrowUp: { x: 0, y: 36 }, ArrowDown: { x: 0, y: -36 },
              };
              const direction = directions[event.key];
              if (!direction) return;
              event.preventDefault();
              setOffset(previous => ({ x: previous.x + direction.x, y: previous.y + direction.y }));
            }}>
            <div className="topology-world" data-compact={compact} style={{ width: map.width, height: map.height, '--node-scale': Math.max(1, .85 / scale),
              transform: `translate3d(${(size.x - map.width * scale) / 2 + offset.x}px, ${(size.y - map.height * scale) / 2 + offset.y}px, 0) scale(${scale})` } as CSSProperties}>
              <GraphEdges map={map} selected={selected} matching={matching} />
              {map.nodes.map(node => <button key={node.id} type="button" className="topology-node graph-node"
                data-kind={node.kind} data-tone={node.tone} data-dim={Boolean(matching && !matching.has(node.id))}
                title={node.label} aria-pressed={selected?.id === node.id} style={{ left: node.x, top: node.y }}
                onClick={() => select(node)} onFocus={event => {
                  if (event.currentTarget.matches(':focus-visible')) select(node, true);
                }}>
                <span className="topology-node-icon"><Icon name={nodeIcons[node.kind]} size={16} /></span>
                <span className="topology-node-text"><strong>{node.label}</strong>
                  <small>{node.kind === 'server' ? routeStatus(node.routes).label : node.kind === 'gateway' ? 'Policy gateway'
                    : node.routes.every(route => !route.client_id) ? 'Definition source' : 'Client'}</small>
                </span>
              </button>)}
            </div>
          </div>
          <div className="topology-zoom" role="group" aria-label="Graph zoom">
            <button type="button" className="icon-button" aria-label="Zoom in" disabled={zoom >= 8} onClick={() => resizeGraph(zoom * 1.2)}><Icon name="plus" size={19} /></button>
            <button type="button" className="icon-button" aria-label="Zoom out" disabled={zoom <= .7} onClick={() => resizeGraph(zoom / 1.2)}><span aria-hidden="true">−</span></button>
            <button type="button" className="icon-button" aria-label="Fit graph" onClick={() => { setOffset({ x: 0, y: 0 }); setZoom(1); }}><Icon name="overview" size={16} /></button>
          </div>
        </div>
        <div className="topology-footer">
          <ul className="topology-legend" aria-label="Graph legend">
            <li data-tone="approved"><span />Approved</li><li data-tone="pending"><span />Needs review</li>
            <li data-tone="blocked"><span />Restricted</li><li className="catalog-route"><span />Catalog route</li>
            <li className="cluster-key"><span />Tool dot</li>
          </ul>
          {native && !demo ? <label className="mcp-setting-toggle"><input type="checkbox" checked={follow}
            onChange={event => { setFollow(event.target.checked); if (event.target.checked) setSelectedId(null); }} />Follow live</label> : null}
        </div>
      </> : <div className="empty">
        <span className="empty-icon"><Icon name="graph" size={29} /></span>
        <h2>{loading ? 'Reading routes…' : error ? 'Graph unavailable' : 'No MCP routes yet'}</h2>
        {!loading && !error ? <button className="button primary" onClick={native ? onConnect : onDemo}>
          {native ? 'Configure connections' : 'Explore guided demo'}
        </button> : null}
      </div>}
    </section>
    {selected && firstRoute ? <aside className="panel topology-inspector" aria-label="Selected node">
      <header className="inspector-heading">
        <span className="inspector-icon"><Icon name={nodeIcons[selected.kind]} size={24} /></span>
        <div><h2>{selected.label}</h2>
          <p>{selected.kind === 'server' ? `MCP server · ${toolCount} ${toolCount === 1 ? 'tool' : 'tools'}`
            : selected.kind === 'gateway' ? 'Managed routes'
              : selectedRoutes.every(route => !route.client_id) ? 'Definition source' : 'Coding client'}</p></div>
        {summary ? <span className="inspector-status" data-tone={summary.tone}>{summary.label}</span> : null}
      </header>
      <dl className="inspector-facts">
        <div><dt>Routes</dt><dd>{selectedRoutes.length}</dd></div>
        {selected.kind === 'server' ? <>
          <div><dt>{firstRoute.client_id ? 'Client' : 'Definition source'}</dt><dd>{[...new Set(selectedRoutes.map(routeLabel))].join(', ')}</dd></div>
          <div><dt>Scope</dt><dd>{firstRoute.kind === 'gateway' ? 'Managed gateway' : 'Catalog only'}</dd></div>
          <div><dt>Connection</dt><dd>{firstRoute.kind === 'review' ? 'Observed' : gatewayState(firstRoute.connection_state ?? '')}</dd></div>
        </> : null}
        {firstRoute.last_checked ? <div><dt>Last checked</dt><dd>{formatTime(firstRoute.last_checked)}</dd></div> : null}
      </dl>
      {selected.kind === 'server' ? <div className="inspector-section">
        <div className="inspector-section-heading"><h3>Tools</h3>
          <button className="text-button" onClick={() => onInspectRoute(firstRoute)}>Open in MCPs <Icon name="arrow" size={14} /></button>
        </div>
        {visibleTools.length ? <ul className="inspector-list">
          {visibleTools.map(tool => <li key={JSON.stringify([tool.source, tool.tool_name])}>
            <button className="text-button" onClick={() => onReview(tool.source, tool.tool_name)}>{tool.tool_name}</button>
            <span>{statusLabel(tool.status)}</span>
          </li>)}
        </ul> : <p className="muted">No tools recorded.</p>}
      </div> : null}
      <div className="inspector-section">
        <div className="inspector-section-heading"><h3><Icon name="activity" size={17} /> Recent calls</h3></div>
        {selectedCalls.length ? <ul className="inspector-list">
          {selectedCalls.map(call => <li key={call.id}>
            <button className="text-button" onClick={() => onActivity(call)}>
              {callLabels[call.state]}<small>{call.tool}</small>
            </button><time dateTime={call.started_at}>{formatTime(call.started_at)}</time>
          </li>)}
        </ul> : <p className="muted">No calls recorded on these routes.</p>}
      </div>
    </aside> : null}
  </div>;
}
