import { useEffect, useMemo, useRef, useState } from 'react';
import type { PointerEvent, RefObject } from 'react';
import type { GraphRoute, GraphTool, ToolRecord } from './types';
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
  onDemo: () => void;
  searchRef: RefObject<HTMLInputElement | null>;
  onActivity: (source: string, tool: string) => void;
  onEvidence: (source: string, tool: string, view: 'definition' | 'history') => void;
}

const pending = new Set(['pending', 'unreviewed', 'review_required']);
const filters = [
  ['all', 'All statuses'], ['needs_review', 'Needs review'], ['approved', 'Approved'],
  ['blocked', 'Blocked'], ['quarantined', 'Quarantined'], ['denied', 'Denied'],
  ['revoked', 'Revoked'],
];
const matches = (tool: GraphTool, filter: string) =>
  filter === 'all' || (filter === 'needs_review' ? pending.has(tool.status) : tool.status === filter);
const routeLabel = (route: GraphRoute) =>
  route.client_label || route.client_id || (route.kind === 'review' ? 'Review only' : 'Gateway');
const toolId = (source: string, name: string) => JSON.stringify([source, name]);
const serverId = (route: GraphRoute) =>
  JSON.stringify([route.kind, route.kind === 'gateway' ? route.server_id : route.source_id, route.connection?.id]);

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
type MapNode = Point & {
  id: string;
  label: string;
  route: GraphRoute;
  kind: 'server' | 'tool' | 'harness' | 'workspace' | 'gateway';
  tool?: GraphTool;
};
type Tone = 'active' | 'completed' | 'attention';

interface Cluster {
  center: Point;
  radius: number;
  color: string;
  server: MapNode;
  nodes: MapNode[];
}

const colors = ['#425382', '#486c75', '#655178', '#57654a', '#756448', '#455e79'];
const angle = Math.PI * (3 - Math.sqrt(5));
const routeKey = (route: GraphRoute) => JSON.stringify([serverId(route), route.source_id]);
const harnessKey = (route: GraphRoute) => route.client_id && route.client_id !== 'direct'
  ? JSON.stringify(['harness', route.client_id]) : null;
const workspaceId = 'workspace';
const gatewayId = 'gateway';

function makeMap(routes: GraphRoute[]) {
  const groups = routes.map((route, index) => ({
    route, index, radius: Math.max(45, Math.sqrt(route.tools.length + 1) * 19),
  })).sort((a, b) => b.radius - a.radius || a.index - b.index);
  const placed: (Point & { radius: number })[] = [];
  const clusters = groups.map(({ route, index, radius }): Cluster => {
    let center: Point = { x: 0, y: 0 };
    for (let step = 0; ; step++) {
      const distance = 30 * Math.sqrt(step);
      const direction = step * angle + index * .13;
      center = { x: Math.cos(direction) * distance * 1.55, y: Math.sin(direction) * distance };
      if (placed.every(point => Math.hypot(point.x - center.x, point.y - center.y) >= point.radius + radius + 24)) break;
    }
    placed.push({ ...center, radius });
    const phase = index * angle;
    const server: MapNode = {
      ...center, id: routeKey(route), label: route.server_id, route, kind: 'server',
    };
    const nodes: MapNode[] = route.tools.map((tool, i) => {
      const bearing = phase + i * angle;
      const distance = radius * (.23 + .72 * Math.sqrt((i + .5) / route.tools.length));
      const irregularity = 1 + .095 * Math.sin(3 * bearing + phase);
      return {
        id: toolId(route.source_id, tool.tool_name), label: tool.tool_name, route, tool, kind: 'tool',
        x: center.x + Math.cos(bearing) * distance * irregularity,
        y: center.y + Math.sin(bearing) * distance * irregularity,
      };
    });
    return { center, radius, color: colors[index % colors.length], server, nodes };
  });
  if (!clusters.length) return { width: 1, height: 1, clusters, nodes: [], links: [] };
  const left = Math.min(...placed.map(point => point.x - point.radius)) - 26;
  const top = Math.min(...placed.map(point => point.y - point.radius)) - 26;
  const right = Math.max(...placed.map(point => point.x + point.radius)) + 26;
  const bottom = Math.max(...placed.map(point => point.y + point.radius)) + 26;
  const nodes = clusters.flatMap(cluster => [cluster.server, ...cluster.nodes]);
  const center = (left + right) / 2;
  const workspace: MapNode = { id: workspaceId, label: 'Workspace', kind: 'workspace', route: routes[0], x: center, y: top - 48 };
  const managed = routes.find(route => route.kind === 'gateway');
  const gateway: MapNode | undefined = managed && {
    id: gatewayId, label: 'DriftGuard gateway', kind: 'gateway', route: managed, x: center, y: top,
  };
  const harnesses = new Map<string, MapNode>();
  for (const route of routes) {
    const id = harnessKey(route);
    if (id && !harnesses.has(id)) {
      harnesses.set(id, { id, label: routeLabel(route), kind: 'harness', route, x: 0, y: top - 15 });
    }
  }
  [...harnesses.values()].forEach((node, index) => {
    node.x = left + (right - left) * (index + 1) / (harnesses.size + 1);
    if (gateway && Math.abs(node.x - center) < 40) node.y -= 9;
  });
  const links: { from: MapNode; to: MapNode; catalog?: boolean }[] = [];
  for (const node of harnesses.values()) links.push({ from: workspace, to: node });
  if (gateway) links.push({ from: workspace, to: gateway });
  const linkedHarnesses = new Set<string>();
  for (const { server } of clusters) {
    const harness = harnesses.get(harnessKey(server.route) ?? '');
    if (gateway && server.route.kind === 'gateway') {
      links.push({ from: gateway, to: server });
      if (harness && !linkedHarnesses.has(harness.id)) {
        linkedHarnesses.add(harness.id);
        links.push({ from: harness, to: gateway });
      }
    } else {
      links.push({ from: harness ?? workspace, to: server, catalog: true });
    }
  }
  nodes.push(workspace, ...harnesses.values());
  if (gateway) nodes.push(gateway);
  const mapTop = top - 68;
  for (const point of [...nodes, ...clusters.map(cluster => cluster.center)]) {
    point.x -= left;
    point.y -= mapTop;
  }
  return { width: right - left, height: bottom - mapTop, clusters, nodes, links };
}

function MapLines({ layout, tones, matching, selected, fit }: {
  layout: ReturnType<typeof makeMap>; tones: Map<string, Tone>; matching: Set<string> | null;
  selected: string; fit: number;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const element = canvas.current;
    const context = element?.getContext('2d');
    if (!element || !context) return;
    const resolution = Math.min(2, 4096 / Math.max(layout.width, layout.height));
    element.width = Math.ceil(layout.width * resolution);
    element.height = Math.ceil(layout.height * resolution);
    context.setTransform(resolution, 0, 0, resolution, 0, 0);
    for (const { center, color, radius, server, nodes } of layout.clusters) {
      const glow = context.createRadialGradient(center.x, center.y, 0, center.x, center.y, radius * 1.24);
      glow.addColorStop(0, color + '55');
      glow.addColorStop(1, color + '00');
      context.fillStyle = glow;
      context.fillRect(center.x - radius * 1.24, center.y - radius * 1.24, radius * 2.48, radius * 2.48);
      for (const node of nodes) {
        const tone = tones.get(node.id);
        const emphasized = tone || selected === node.id || selected === server.id;
        context.strokeStyle = tone === 'attention' ? '#ff9d9e' : tone ? '#83efdc'
          : emphasized ? '#a7c7f4' : matching && !matching.has(node.id) ? '#67738c28' : '#9ba8bd57';
        context.lineWidth = (tone ? 3.2 : emphasized ? 1.5 : .75) / fit;
        context.shadowColor = tone ? context.strokeStyle : 'transparent';
        context.shadowBlur = tone ? 15 : 0;
        const dx = node.x - center.x;
        const dy = node.y - center.y;
        const sector = Math.round(Math.atan2(dy, dx) * 4 / Math.PI) * Math.PI / 4;
        context.beginPath();
        context.moveTo(center.x, center.y);
        if (node.kind === 'tool' && Math.hypot(dx, dy) > 46) {
          context.lineTo(center.x + Math.cos(sector) * radius * .27, center.y + Math.sin(sector) * radius * .27);
        }
        context.lineTo(node.x, node.y);
        context.stroke();
      }
    }
    for (const { from, to, catalog } of layout.links) {
      const tone = tones.has(from.id) && tones.get(to.id);
      context.strokeStyle = tone === 'attention' ? '#ff9d9e' : tone ? '#83efdc'
        : selected === to.id || selected === from.id ? '#a7c7f4a0' : '#839ac34b';
      context.lineWidth = (tone ? 3.2 : .8) / fit;
      context.shadowColor = tone ? context.strokeStyle : 'transparent';
      context.shadowBlur = tone ? 15 : 0;
      context.setLineDash(catalog ? [3 / fit, 5 / fit] : []);
      const midY = (from.y + to.y) / 2;
      context.beginPath();
      context.moveTo(from.x, from.y);
      context.bezierCurveTo(from.x, midY, to.x, midY, to.x, to.y);
      context.stroke();
    }
  }, [layout, matching, fit, selected, tones]);
  return <canvas ref={canvas} className="graph-edges" aria-hidden="true" />;
}

export function ConnectionGraph({ calls, preferences, routes, tools, sources, loading, error, demo, native, onConnect, onDemo, searchRef, onActivity, onEvidence }: Props) {
  const graph = useMemo(() => {
    const known = new Set(routes?.map(route => route.source_id));
    return [...(routes ?? []), ...reviewRoutes(tools, sources).filter(route => !known.has(route.source_id))]
      .flatMap(connectorRoutes);
  }, [routes, tools, sources]);
  const layout = useMemo(() => makeMap(graph), [graph]);
  const nodeMap = useMemo(() => new Map(layout.nodes.map(node => [node.id, node])), [layout]);
  const [query, setQuery] = useState('');
  const [filter, setFilter] = useState('all');
  const [selectedId, setSelected] = useState('');
  const [showResults, setShowResults] = useState(false);
  const [followLive, setFollowLive] = useState(preferences.follow);
  const [zoom, setZoom] = useState(1);
  const [focus, setFocus] = useState<Point | null>(null);
  const [size, setSize] = useState<Point>({ x: 0, y: 0 });
  const [dragging, setDragging] = useState(false);
  const viewport = useRef<HTMLDivElement>(null);
  const playedCall = useRef<number | null>(null);
  const [cinematic, setCinematic] = useState<number | null>(null);
  const drag = useRef<{ origin: Point; focus: Point } | null>(null);
  const selected = nodeMap.get(selectedId);
  const latest = calls.find(call => call.state === 'active') ?? calls.find(call => call.state !== 'unconfirmed');
  const latestNode = latest && nodeMap.get(toolId(latest.source, latest.tool));
  const latestIsRecent = latest && (latest.state === 'active' ||
    Date.now() - Date.parse(latest.ended_at ?? latest.started_at) < 15000);
  const focusId = followLive && preferences.highlight && latestIsRecent ? latestNode?.id : undefined;

  useEffect(() => {
    const element = viewport.current;
    if (!element) return;
    const resize = new ResizeObserver(([entry]) => setSize({ x: entry.contentRect.width, y: entry.contentRect.height }));
    resize.observe(element);
    return () => resize.disconnect();
  }, [graph.length > 0]);


  const term = query.trim().toLocaleLowerCase();
  const results = layout.nodes.filter(node => (
    (!term || [node.label, node.route.server_id, routeLabel(node.route)].some(label => label.toLocaleLowerCase().includes(term))) &&
    (filter === 'all' || !!node.tool && matches(node.tool, filter))
  ));
  const searching = Boolean(term || filter !== 'all');
  const matching = searching ? new Set(results.map(node => node.id)) : null;
  const toolbarInset = size.x < 550 ? 110 : 64;
  const fit = Math.max(.01, Math.min(size.x / layout.width, (size.y - toolbarInset) / layout.height));
  const scale = fit * zoom;
  const center = focus ?? { x: layout.width / 2, y: layout.height / 2 };
  const offset = { x: size.x / 2 - center.x * scale, y: (size.y + toolbarInset) / 2 - center.y * scale };
  const callId = latest?.id;
  useEffect(() => {
    if (!focusId || callId === undefined || size.x === 0 || playedCall.current === callId) return;
    const tool = nodeMap.get(focusId);
    const server = tool && nodeMap.get(routeKey(tool.route));
    if (!tool || !server) return;
    playedCall.current = callId;
    const distance = Math.hypot(server.x - tool.x, server.y - tool.y);
    const framing = Math.min(size.x, size.y - toolbarInset) / (Math.max(distance, 55) * fit * 2.3);
    setCinematic(callId);
    setZoom(Math.min(2.8, Math.max(1.3, framing)));
    setFocus({ x: (tool.x + server.x) / 2, y: (tool.y + server.y) / 2 });
  }, [callId, focusId, fit, nodeMap, size.x, size.y, toolbarInset]);

  useEffect(() => {
    if (cinematic === null) return;
    const timer = window.setTimeout(() => setCinematic(null), 1650);
    return () => window.clearTimeout(timer);
  }, [cinematic]);
  const tones = new Map<string, Tone>();
  if (preferences.highlight) {
    for (const call of [...calls].reverse()) {
      if (call.state === 'unconfirmed' || (call.state !== 'active' &&
        Date.now() - Date.parse(call.ended_at ?? call.started_at) >= 15000)) continue;
      const node = nodeMap.get(toolId(call.source, call.tool));
      if (!node) continue;
      const tone = call.state === 'active' || call.state === 'completed' ? call.state : 'attention';
      const server = routeKey(node.route);
      for (const id of [node.id, server, workspaceId, gatewayId, harnessKey(node.route)].filter((id): id is string => id !== null)) {
        if (tones.get(id) !== 'active') tones.set(id, tone);
      }
    }
  }

  const centerNode = (node: MapNode) => {
    setCinematic(null);
    setSelected(node.id);
    setFocus(node);
    if (showResults) setZoom(previous => Math.max(1.5, previous));
    setShowResults(false);
    setFollowLive(false);
  };
  const adjustZoom = (value: number) => {
    setCinematic(null);
    setFollowLive(false);
    setZoom(Math.min(8, Math.max(.65, value)));
  };
  const startPan = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0 || (event.target as Element).closest('button')) return;
    drag.current = { origin: { x: event.clientX, y: event.clientY }, focus: center };
    event.currentTarget.setPointerCapture(event.pointerId);
  };
  const movePan = (event: PointerEvent<HTMLDivElement>) => {
    if (!drag.current) return;
    const { origin, focus: start } = drag.current;
    if (Math.hypot(event.clientX - origin.x, event.clientY - origin.y) < 3 && !dragging) return;
    setFollowLive(false);
    setCinematic(null);
    setDragging(true);
    setFocus({ x: start.x - (event.clientX - origin.x) / scale, y: start.y - (event.clientY - origin.y) / scale });
  };
  const endPan = () => { drag.current = null; setDragging(false); };

  if (!graph.length) return <section className="panel graph-empty">
    <Icon name="graph" size={28} />
    <h2>{loading ? 'Loading graph…' : error ? 'Graph unavailable' : 'No MCPs found'}</h2>
    {error ? <p>{error}</p> : null}
    {!loading && !error ? <button className="button primary" onClick={native ? onConnect : onDemo}>
      {native ? 'Connect MCPs' : 'Open demo'}
    </button> : null}
  </section>;

  return <section className="panel graph-panel" aria-label="Connection graph">
    <div className="graph-toolbar">
      <div className="graph-search">
        <label className="search-field"><Icon name="search" size={16} />
          <input ref={searchRef} type="search" aria-label="Search nodes" placeholder="Search nodes…"
            value={query} onFocus={() => setShowResults(true)} onChange={event => { setQuery(event.target.value); setShowResults(true); }}
            onKeyDown={event => {
              if (event.key === 'Escape') setShowResults(false);
              if (event.key === 'Enter' && results[0]) { event.preventDefault(); centerNode(results[0]); }
            }} />
        </label>
        {showResults && searching ? <div className="graph-results" aria-label="Matching nodes">
          {results.length ? results.map(node => <button key={node.id} onClick={() => centerNode(node)}>
            <strong>{node.label}</strong><small>{node.kind === 'server' ? routeLabel(node.route) : node.route.server_id}</small>
          </button>) : <p>No matching nodes</p>}
        </div> : null}
      </div>
      {demo ? <span className="graph-demo">Demo</span> : null}
      <select aria-label="Tool status" value={filter} onChange={event => { setFilter(event.target.value); setShowResults(true); }}>
        {filters.map(([id, label]) => <option key={id} value={id}>{label}</option>)}
      </select>
      {native && !demo ? <label className="mcp-setting-toggle"><input type="checkbox" checked={followLive}
        onChange={event => setFollowLive(event.target.checked)} />Follow live</label> : null}
      <div className="graph-zoom" role="group" aria-label="Graph zoom">
        <button className="icon-button" aria-label="Zoom out" disabled={zoom <= .65} onClick={() => adjustZoom(zoom / 1.25)}>−</button>
        <button className="button subtle" aria-label="Fit graph" onClick={() => { setCinematic(null); setFocus(null); setZoom(1); setSelected(''); }}>Fit</button>
        <button className="icon-button" aria-label="Zoom in" disabled={zoom >= 8} onClick={() => adjustZoom(zoom * 1.25)}>+</button>
      </div>
    </div>
    {error ? <p className="graph-note" role="status">{error}</p> : null}
    <div ref={viewport} className="graph-viewport" role="region" aria-label="MCP topology" tabIndex={0}
      data-dragging={dragging} onPointerDown={startPan} onPointerMove={movePan}
      onPointerUp={endPan} onPointerCancel={endPan} onLostPointerCapture={endPan}
      onKeyDown={event => {
        if (event.target !== event.currentTarget) return;
        if (event.key === '+' || event.key === '=' || event.key === '-') {
          event.preventDefault();
          adjustZoom(zoom * (event.key === '-' ? .8 : 1.25));
          return;
        }
        const steps: Record<string, Point> = { ArrowLeft: { x: -1, y: 0 }, ArrowRight: { x: 1, y: 0 },
          ArrowUp: { x: 0, y: -1 }, ArrowDown: { x: 0, y: 1 } };
        const step = steps[event.key];
        if (!step) return;
        event.preventDefault();
        setFollowLive(false);
        setFocus({ x: center.x + step.x * 50 / scale, y: center.y + step.y * 50 / scale });
      }}>
      <div className="graph-camera" data-cinematic={cinematic !== null}
        style={{ width: layout.width, height: layout.height,
          transform: `translate3d(${offset.x}px, ${offset.y}px, 0) scale(${scale})` }}>
      <MapLines layout={layout} tones={tones} matching={matching} selected={selectedId} fit={fit} />
      {layout.nodes.map(node => <button type="button" className="graph-node" key={node.id}
        aria-label={node.tool ? `${node.label} · ${node.route.server_id} · ${statusLabel(node.tool.status)}` : `${node.label} · ${routeLabel(node.route)}`}
        aria-pressed={selectedId === node.id} data-kind={node.kind} data-tone={tones.get(node.id)}
        data-dim={Boolean(matching && !matching.has(node.id) && !tones.has(node.id))}
        style={{ left: node.x, top: node.y, transform: `translate(-50%, -50%) scale(${1 / scale})` }}
        onClick={() => centerNode(node)} onFocus={event => {
          const x = offset.x + node.x * scale;
          const y = offset.y + node.y * scale;
          if (event.currentTarget.matches(':focus-visible') && (x < 16 || y < 16 || x > size.x - 16 || y > size.y - 16)) {
            setFollowLive(false);
            setFocus(node);
          }
        }}>
        <span className="graph-dot" /><span className="graph-label" aria-hidden="true">{node.label}</span>
      </button>)}
      </div>
      {cinematic !== null && latestNode ? <div key={cinematic} className="graph-call-focus"
        data-tone={tones.get(latestNode.id)} aria-hidden="true">
        <strong>{latestNode.route.server_id}</strong><code>{latestNode.label}</code>
      </div> : null}
    </div>
    <div className="graph-pagination">
      <span>{graph.length} MCP routes · {layout.nodes.filter(node => node.kind === 'tool').length} tools</span>
      {latest && native && !demo ? <span role="status" className="graph-latest">
        <span className="dot" data-tone={latest.state} />
        {latest.state === 'active' ? 'Running' : latest.state === 'completed' ? 'Completed' : latest.state === 'blocked' ? 'Blocked' : 'Failed'}
        {' · '}{latestNode ? <button className="text-button" onClick={() => centerNode(latestNode)}>{latestNode.label}</button> : latest.tool}
      </span> : null}
    </div>
    {selected ? <section className="graph-evidence" aria-label="Selected node">
      <div><h2>{selected.label}</h2>
        <p>{selected.kind === 'workspace' ? 'Catalog and managed routes' : selected.kind === 'gateway' ? 'Policy applies to managed calls' : [routeLabel(selected.route), selected.tool ? selected.route.server_id : null,
          selected.tool ? statusLabel(selected.tool.status) : selected.route.kind === 'review' ? 'Catalog only' : gatewayState(selected.route.connection_state ?? ''),
          selected.route.last_checked ? `Checked ${formatTime(selected.route.last_checked)}` : null].filter(Boolean).join(' · ')}</p></div>
      <div>{selected.tool ? <>
        <button className="button subtle" onClick={() => onActivity(selected.route.source_id, selected.label)}>Activity</button>
        <button className="button subtle" onClick={() => onEvidence(selected.route.source_id, selected.label, 'history')}>Version history</button>
        <button className="button primary" onClick={() => onEvidence(selected.route.source_id, selected.label, 'definition')}>Review</button>
      </> : <button className="button subtle" onClick={onConnect}>Connections</button>}</div>
    </section> : null}
  </section>;
}
