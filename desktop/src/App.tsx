import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { AuditEvent, BridgeRequest, CatalogSync, DefinitionAlerts, GraphRoute, HistoryVersion, MonitoringSettings, Page, Review, ReviewAction, ToolRecord, Workspace } from './types';
import { DemoWorkspace, emptyOverview, hasNativeBridge, request, statusLabel, toolKey } from './bridge';
import { Icon } from './Icon';
import type { IconName } from './Icon';
import { Dialog } from './Dialog';
import { ReviewPanel, classLabels } from './ReviewPanel';
import { Timeline } from './Timeline';
import { emptyCatalogFilters, filterCatalog, ToolCatalog } from './ToolCatalog';
import { LiveConnection } from './LiveConnection';
import { catalogLabel } from './catalog-connections';
import { ConnectionGraph } from './ConnectionGraph';
import { HarnessStatus } from './HarnessStatus';
import { AskPrompt } from './AskPrompt';
import type { AskAnswer } from './AskPrompt';
import { useEngineEvents } from './useEngineEvents';
import { fallbackInterval } from './engine-events';
import { McpActivity } from './McpActivity';
import { ApprovalSettings, McpSettings, readGraphPreferences } from './McpSettings';
import { AuditCheck, ProtectionSettings } from './ProtectionSettings';
import { Sentinel } from './Sentinel';
import type { SentinelCall } from './Sentinel';
import { Disclosure } from './Disclosure';
import { downloadText, formatTime, matchesActivityFilter, safeAuditExport } from './review-utils';

const navigation: { page: Page; label: string; icon: IconName; shortcut: string }[] = [
  { page: 'graph', label: 'Graph', icon: 'graph', shortcut: '1' },
  { page: 'mcps', label: 'MCPs', icon: 'connections', shortcut: '2' },
  { page: 'activity', label: 'Activity', icon: 'activity', shortcut: '3' },
];
const initialWorkspace: Workspace = { overview: emptyOverview, tools: [], activity: [] };
type Theme = 'system' | 'dark' | 'light';

function Empty({ icon, title, children, action, onAction }: { icon: IconName; title: string; children: string; action?: string; onAction?: () => void }) {
  return <div className="empty"><span className="empty-icon"><Icon name={icon} size={32} /></span><h2>{title}</h2><p>{children}</p>
    {action ? <button className="button primary" onClick={onAction}>{action}<Icon name="arrow" size={16} /></button> : null}</div>;
}

function VersionHistoryDialog({ target, send, onClose }: {
  target: Pick<ToolRecord, 'server_id' | 'tool_name'>;
  send: <T>(payload: BridgeRequest) => Promise<T>;
  onClose: () => void;
}) {
  const [history, setHistory] = useState<HistoryVersion[] | null>(null);
  const [error, setError] = useState('');
  useEffect(() => {
    let active = true;
    void send<HistoryVersion[]>({ action: 'history', ...target })
      .then(result => { if (active) setHistory(result); })
      .catch(failure => { if (active) setError(failure instanceof Error ? failure.message : 'Could not load version history.'); });
    return () => { active = false; };
  }, [send, target]);
  return <Dialog title={`Version history · ${target.tool_name}`} wide onClose={onClose}>
    {error ? <p role="alert">{error}</p> : history ? <Timeline history={history} /> : <p role="status">Reading version history…</p>}
  </Dialog>;
}

export default function App() {
  const [page, setPage] = useState<Page>(() => readGraphPreferences().startup);
  const [openConnections, setOpenConnections] = useState(false);
  const [workspaceMenu, setWorkspaceMenu] = useState(false);
  const [versionTarget, setVersionTarget] = useState<Pick<ToolRecord, 'server_id' | 'tool_name'> | null>(null);
  const [workspace, setWorkspace] = useState<Workspace>(initialWorkspace);
  const [demo, setDemo] = useState<DemoWorkspace | null>(null);
  const [selectedKey, setSelectedKey] = useState('');
  const [catalogFilters, setCatalogFilters] = useState(emptyCatalogFilters);
  const [review, setReview] = useState<Review | null>(null);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [approvalError, setApprovalError] = useState('');
  const [notice, setNotice] = useState('');
  const [definitionAlerts, setDefinitionAlerts] = useState<DefinitionAlerts>({ unread: 0, latest: null });
  const [alertBusy, setAlertBusy] = useState(false);
  const [query, setQuery] = useState('');
  const [activityFilter, setActivityFilter] = useState('all');
  const [activityTool, setActivityTool] = useState<Pick<ToolRecord, 'server_id' | 'tool_name'> | null>(null);
  const [toolEvents, setToolEvents] = useState<AuditEvent[] | null>(null);
  const [refreshCount, setRefreshCount] = useState(0);
  const [graphRoutes, setGraphRoutes] = useState<GraphRoute[] | null>(null);
  const [graphLoading, setGraphLoading] = useState(false);
  const [graphError, setGraphError] = useState('');
  const [activityCallId, setActivityCallId] = useState<number | null>(null);
  const [sentinelCalls, setSentinelCalls] = useState<SentinelCall[]>([]);
  const [sentinelRefresh, setSentinelRefresh] = useState(0);
  const [catalogSync, setCatalogSync] = useState<CatalogSync | null>(null);
  const [catalogSyncing, setCatalogSyncing] = useState(false);
  const [catalogError, setCatalogError] = useState('');
  const [rustEngine, setRustEngine] = useState(false);
  const [monitoring, setMonitoring] = useState<MonitoringSettings | null>(null);
  const [monitoringError, setMonitoringError] = useState('');
  const [graphPreferences, setGraphPreferences] = useState(readGraphPreferences);
  const [showCatalogChecks, setShowCatalogChecks] = useState<boolean | null>(null);
  const [approval, setApproval] = useState<Review | null>(null);
  const [exportOpen, setExportOpen] = useState(false);
  const [theme, setTheme] = useState<Theme>(() => {
    try { const stored = localStorage.getItem('driftguard.theme.v1'); return stored === 'light' || stored === 'system' ? stored : stored === 'dark' ? 'dark' : 'light'; } catch { return 'light'; }
  });
  const requestSequence = useRef(0);
  const alertSequence = useRef(0);
  const latestAlertId = useRef(0);
  const catalogRequest = useRef<Promise<void> | null>(null);
  const demoActive = useRef(false);
  demoActive.current = !!demo;
  const searchRef = useRef<HTMLInputElement>(null);
  const native = hasNativeBridge();
  const engine = useEngineEvents(native);
  const [dismissedAsks, setDismissedAsks] = useState<number[]>([]);
  const [askBusy, setAskBusy] = useState(false);
  const [askError, setAskError] = useState('');
  const sources = useMemo(() => new Map(workspace.overview.server_list?.map(source =>
    [source.server_id, source.display_name || source.server_id])), [workspace.overview.server_list]);
  const filteredTools = useMemo(() => filterCatalog(workspace.tools, sources, catalogFilters),
    [workspace.tools, sources, catalogFilters]);
  const selectedTool = filteredTools.find(tool => toolKey(tool) === selectedKey) ?? filteredTools[0];
  const currentReview = review && selectedTool && toolKey(review) === toolKey(selectedTool) ? review : null;
  const send = useCallback(<T,>(payload: BridgeRequest): Promise<T> => demo ? demo.request<T>(payload) : request<T>(payload), [demo]);

  const reload = useCallback(async (quiet = false) => {
    const sequence = ++requestSequence.current;
    if (!quiet) { setLoading(true); setError(''); }
    if (!demo && !native) { setWorkspace(initialWorkspace); setLoading(false); return initialWorkspace; }
    try {
      const [overview, tools, activity] = await Promise.all([
        send<Workspace['overview']>({ action: 'overview' }), send<ToolRecord[]>({ action: 'list_tools', summary: true }), send<AuditEvent[]>({ action: 'activity' }),
      ]);
      if (sequence === requestSequence.current) {
        const next = { overview, tools, activity };
        setWorkspace(next); setRefreshCount(count => count + 1);
        return next;
      }
    } catch (failure) { if (!quiet && sequence === requestSequence.current) setError(failure instanceof Error ? failure.message : 'Unable to read the local workspace.'); }
    finally { if (sequence === requestSequence.current) setLoading(false); }
    return null;
  }, [demo, native, send]);

  useEffect(() => { void reload(); return () => { requestSequence.current += 1; }; }, [reload]);
  // The engine says when something changed, so the workspace refreshes then instead of on a timer.
  useEffect(() => { if (engine.version > 0 && !demo) void reload(true); }, [engine.version, demo, reload]);
  const visibleAsk = demo ? undefined : engine.asks.find(ask => !dismissedAsks.includes(ask.id));
  const answerAsk = async (ask: { id: number }, answer: AskAnswer) => {
    setAskBusy(true); setAskError('');
    try {
      await request({ action: 'answer_ask', id: ask.id, decision: answer.decision, scope: answer.scope });
      setDismissedAsks(current => [...current, ask.id]);
    } catch (failure) {
      setAskError(failure instanceof Error ? failure.message : 'The answer could not be saved.');
    } finally { setAskBusy(false); }
  };
  useEffect(() => {
    if (!native || demo) return;
    let active = true;
    void request<{ engine?: string }>({ action: 'runtime_info' }).then(info => {
      if (!active || info.engine !== 'rust') return;
      setRustEngine(true);
      void request<MonitoringSettings>({ action: 'monitoring_settings' })
        .then(settings => { if (active) setMonitoring(settings); })
        .catch(failure => { if (active) setMonitoringError(failure instanceof Error
          ? failure.message : 'Could not load monitoring settings.'); });
    }).catch(() => {});
    return () => { active = false; };
  }, [demo, native]);
  const syncCatalogs = useCallback(() => {
    if (catalogRequest.current) return catalogRequest.current;
    setCatalogSyncing(true); setCatalogError('');
    const task = request<CatalogSync>({ action: 'sync_harness_catalogs' })
      .then(async result => { setCatalogSync(result); if (!demoActive.current) await reload(true); })
      .catch(failure => { setCatalogError(failure instanceof Error ? failure.message : 'Could not discover MCP tools.'); })
      .finally(() => { catalogRequest.current = null; setCatalogSyncing(false); });
    catalogRequest.current = task;
    return task;
  }, [reload]);
  useEffect(() => {
    if (!native || demo || !monitoring?.discovery_enabled) return;
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    const poll = async () => {
      try {
        const status = await request<{ harnesses?: { installed: boolean }[]; codex_routes?: string[] }>({ action: 'live_status' });
        if (active && (status.codex_routes?.length || status.harnesses?.some(client => client.installed))) await syncCatalogs();
      } catch {
        // Discovery retries on the next interval.
      }
      if (active) timer = setTimeout(() => { void poll(); }, monitoring.discovery_seconds * 1000);
    };
    void poll();
    return () => { active = false; clearTimeout(timer); };
  }, [demo, native, monitoring?.discovery_enabled, monitoring?.discovery_seconds, syncCatalogs]);
  useEffect(() => {
    if (!native || demo) return;
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    setGraphLoading(true);
    setGraphError('');
    const poll = async () => {
      try {
        const [routes, calls] = await Promise.all([
          request<GraphRoute[]>({ action: 'connection_graph' }),
          request<SentinelCall[]>({ action: 'sentinel_calls' }).catch(() => null),
        ]);
        if (!active) return;
        setGraphRoutes(routes);
        if (calls) setSentinelCalls(calls);
        setGraphError('');
      } catch (failure) {
        if (active) setGraphError(failure instanceof Error ? failure.message : 'Unable to read the connection graph.');
      } finally {
        if (active) {
          setGraphLoading(false);
          timer = setTimeout(() => { void poll(); }, fallbackInterval(engine.connected, page === 'graph' ? 1000 : 5000));
        }
      }
    };
    void request<{ engine?: string }>({ action: 'runtime_info' }).then(info => {
      if (!active) return;
      if (info.engine === 'rust') void poll();
      else { setGraphRoutes(null); setGraphLoading(false); }
    }).catch(() => { if (active) setGraphLoading(false); });
    return () => { active = false; clearTimeout(timer); };
  }, [demo, native, page, refreshCount, sentinelRefresh, engine.connected]);
  useEffect(() => {
    if (!native || demo) return;
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    const poll = async () => {
      const sequence = ++alertSequence.current;
      try {
        const next = await request<DefinitionAlerts>({ action: 'definition_alerts' });
        if (active && sequence === alertSequence.current) {
          setDefinitionAlerts(next);
          const nextId = Math.max(next.latest?.id ?? 0, next.catalog_revision ?? 0);
          if (nextId > latestAlertId.current && await reload(true)) {
            latestAlertId.current = nextId;
          }
        }
      } catch {
        // Keep the last alert while the local engine is busy.
      }
      if (active) timer = setTimeout(() => { void poll(); }, fallbackInterval(engine.connected, 2500));
    };
    void poll();
    return () => { active = false; clearTimeout(timer); };
  }, [demo, native, reload, engine.connected]);
  useEffect(() => {
    if (!native || demo || page !== 'activity') return;
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    const scoped = activityTool && graphRoutes !== null;
    const poll = async () => {
      try {
        const activity = await request<AuditEvent[]>(scoped
          ? { action: 'tool_activity', ...activityTool } : { action: 'activity' });
        if (active && scoped) setToolEvents(activity);
        else if (active) setWorkspace(current => ({ ...current, activity }));
      } catch {
        // Keep the last recorded events while the local engine is busy.
      }
      if (active) timer = setTimeout(() => { void poll(); }, fallbackInterval(engine.connected, 2500));
    };
    void poll();
    return () => { active = false; clearTimeout(timer); };
  }, [activityTool, demo, native, page, graphRoutes, engine.connected, engine.version]);
  useEffect(() => {
    window.scrollTo({ top: 0 });
    document.getElementById('main-content')?.focus({ preventScroll: true });
  }, [page]);
  useEffect(() => {
    let active = true;
    if (page !== 'mcps' || !selectedTool || (!native && !demo)) return;
    const payload = { server_id: selectedTool.server_id, tool_name: selectedTool.tool_name };
    void send<Review>({ action: 'review', ...payload })
      .then(nextReview => { if (active) setReview(nextReview); })
      .catch(failure => { if (active) setError(failure instanceof Error ? failure.message : 'Unable to load review evidence.'); });
    return () => { active = false; };
  }, [page, selectedTool?.server_id, selectedTool?.tool_name, refreshCount, native, demo, send]);
  useEffect(() => {
    const media = matchMedia('(prefers-color-scheme: dark)');
    const apply = () => { document.documentElement.dataset.theme = theme === 'system' ? (media.matches ? 'dark' : 'light') : theme; };
    apply(); media.addEventListener('change', apply);
    try { localStorage.setItem('driftguard.theme.v1', theme); } catch { /* A theme preference is optional. */ }
    return () => media.removeEventListener('change', apply);
  }, [theme]);
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (document.querySelector('dialog[open]')) return;
      if (event.metaKey || event.ctrlKey) {
        const destination = navigation.find(item => item.shortcut === event.key);
        if (destination) {
          event.preventDefault(); setPage(destination.page);
        }
        else if (event.key === 'k') { event.preventDefault(); searchRef.current?.focus(); }
        else if (event.key === ',') { event.preventDefault(); setWorkspaceMenu(true); }
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  const configureMcp = () => {
    setPage('mcps');
    setOpenConnections(true);
  };
  const openReview = (tool: Pick<ToolRecord, 'server_id' | 'tool_name'>) => {
    setSelectedKey(toolKey(tool)); setCatalogFilters(emptyCatalogFilters);
    setOpenConnections(false); setPage('mcps');
  };
  const openVersionHistory = (tool: Pick<ToolRecord, 'server_id' | 'tool_name'>) => {
    setVersionTarget({ server_id: tool.server_id, tool_name: tool.tool_name }); setPage('activity');
  };
  const openGraphReview = async (source: string, name: string) => {
    const tool = { server_id: source, tool_name: name };
    const contains = (data: Workspace) => data.tools.some(item => item.server_id === source && item.tool_name === name);
    if (!contains(workspace)) {
      const next = await reload();
      if (!next) return;
      if (!contains(next)) {
        setError('This tool is no longer in the current catalog.');
        return;
      }
    }
    openReview(tool);
  };
  const openToolActivity = (call: SentinelCall) => {
    setActivityCallId(call.id);
    setActivityTool({ server_id: call.source, tool_name: call.tool });
    setToolEvents(null);
    setActivityFilter('all');
    setQuery('');
    setPage('activity');
  };
  const dismissChanges = async () => {
    if (!definitionAlerts.new_mcp || alertBusy) return;
    const through_id = definitionAlerts.new_mcp.id;
    setAlertBusy(true);
    try {
      ++alertSequence.current;
      const next = await request<DefinitionAlerts>({ action: 'dismiss_definition_alerts', through_id });
      ++alertSequence.current;
      setDefinitionAlerts(next);
    } catch (failure) { setError(failure instanceof Error ? failure.message : 'Could not dismiss change alerts.'); }
    finally { setAlertBusy(false); }
  };
  const decide = async (action: ReviewAction) => {
    if (busy) return;
    const decision = approval ?? currentReview;
    if (!decision) return;
    if (action === 'approve' && !approval) { setApprovalError(''); setApproval(decision); return; }
    setBusy(true); setError(''); setApprovalError('');
    try {
      const tool = { server_id: decision.server_id, tool_name: decision.tool_name };
      if (action === 'block_tool' || action === 'unblock_tool' || action === 'block_tool_all' || action === 'unblock_tool_all') {
        const result = await send<Review>({ action, ...tool });
        setNotice(action === 'block_tool_all' ? 'Tool blocked across harnesses.'
          : action === 'block_tool' ? 'Tool blocked on this route.'
          : result.blocked ? 'Another block still applies to this tool.' : 'Tool unblocked. Review its current version.');
        await reload();
        return;
      }
      await send({ action, ...tool, expected_sha256: decision.sha256, expected_revision: decision.revision });
      setApproval(null);
      const catalogOnly = !demo && decision.server_id.startsWith('harness:');
      const status = statusLabel(action === 'approve' ? 'approved' : action === 'deny' ? 'denied' : 'quarantined');
      setNotice(catalogOnly
        ? action === 'release_quarantine'
          ? 'Catalog quarantine released. Runtime access is controlled by the host.'
          : `Catalog decision recorded: ${status}. Runtime access is controlled by the host.`
        : action === 'release_quarantine' ? 'Quarantine released. This version needs review.'
          : `${demo ? 'Demo decision' : 'Decision'} saved: ${status}.`);
      await reload();
    } catch (failure) {
      const message = failure instanceof Error ? failure.message : 'The decision could not be saved.';
      if (approval) {
        // Show the error inside the dialog, where the user is looking.
        setApprovalError(message);
        // A stale review means the version changed. Reload it so the dialog shows the current one.
        if (/stale|no longer|reload/i.test(message)) await reload();
      } else {
        setError(message);
      }
    }
    finally { setBusy(false); }
  };
  const startDemo = () => {
    setDemo(new DemoWorkspace()); setSelectedKey(''); setActivityTool(null);
    setCatalogFilters(emptyCatalogFilters); setOpenConnections(false); setPage('graph');
  };
  const exitDemo = () => {
    setDemo(null); setSelectedKey(''); setActivityTool(null); setCatalogFilters(emptyCatalogFilters);
    setWorkspace(initialWorkspace); setPage('graph'); setNotice('');
  };
  const events = (activityTool ? toolEvents ?? workspace.activity : workspace.activity).filter(event =>
    (!activityTool || (event.server_id === activityTool.server_id && event.tool_name === activityTool.tool_name)) &&
    matchesActivityFilter(event.event, activityFilter) &&
    `${event.event} ${event.server_id ?? ''} ${event.tool_name ?? ''}`.toLowerCase().includes(query.toLowerCase()));
  const heading = navigation.find(item => item.page === page)?.label ?? 'Graph';

  return <div className="workbench">
    <a href="#main-content" className="skip-link">Skip to content</a>
    <header className="workbench-bar">
      <div className="workbench-brand"><Icon name="shield" size={28} /><strong>DriftGuard</strong></div>
      <nav className="workbench-tabs" aria-label="Main navigation">
        {navigation.map(item => <button key={item.page}
          aria-current={page === item.page ? 'page' : undefined}
          onClick={() => { setPage(item.page); setQuery(''); }}>
          <Icon name={item.icon} size={18} />{item.label}
        </button>)}
      </nav>
      <div className="workbench-meta">
        <span className="workspace-chip"><Icon name="connections" size={15} />{demo ? 'Demo workspace' : 'Local workspace'}</span>
        <span className="workspace-chip" data-connected={!demo && native && engine.connected}>
          <span className="dot" />{demo ? 'Fixture data' : !native ? 'Browser preview' : engine.connected ? 'Connected' : 'Local desktop'}
        </span>
        <button className="button subtle" aria-label="Workspace options" title="Workspace options" onClick={() => setWorkspaceMenu(true)}>
          <Icon name="settings" size={17} />
        </button>
      </div>
    </header>
    <main id="main-content" tabIndex={-1} className="workbench-main" data-page={page}>
      {!demo && engine.asks.length > 0 && !visibleAsk ? <div className="ask-banner" role="status">
        <span>{engine.asks.length} {engine.asks.length === 1 ? 'call is' : 'calls are'} waiting for your answer. Unanswered calls are denied.</span>
        <button className="button primary" onClick={() => setDismissedAsks([])}>Review requests</button>
      </div> : null}
      {error ? <div className="error-banner" role="alert"><Icon name="alert" /><span>{error}</span>
        <button className="icon-button" onClick={() => setError('')} aria-label="Dismiss error"><Icon name="close" /></button>
      </div> : null}
      {notice ? <div className="notice" role="status"><Icon name="check" /><span>{notice}</span>
        <button className="icon-button" onClick={() => setNotice('')} aria-label="Dismiss notification"><Icon name="close" /></button>
      </div> : null}
      {!demo && page === 'mcps' && definitionAlerts.new_mcp ? <div className="notice" role="status">
        <Icon name="connections" /><span>New MCP: {definitionAlerts.new_mcp.detail.name || definitionAlerts.new_mcp.server_id}</span>
        <button className="icon-button" disabled={alertBusy} onClick={() => void dismissChanges()} aria-label="Dismiss new MCP notice"><Icon name="close" /></button>
      </div> : null}
      {page === 'graph' ? <ConnectionGraph routes={demo ? null : graphRoutes}
        calls={demo ? [] : sentinelCalls} preferences={graphPreferences} tools={workspace.tools}
        sources={sources} loading={graphLoading || loading} error={demo ? '' : graphError}
        demo={!!demo} native={native} onConnect={configureMcp} onDemo={startDemo}
        searchRef={searchRef} onActivity={openToolActivity} onReview={(source, name) => void openGraphReview(source, name)}
        onInspectRoute={route => {
          if (route.tools[0]) void openGraphReview(route.source_id, route.tools[0].tool_name);
          else configureMcp();
        }} /> : null}
      {page !== 'graph' ? <div className="workbench-page-heading">
        <div><h1>{heading}</h1><p>{page === 'mcps' ? 'Configure servers and review tool access.' : 'Inspect calls, tool changes, and decisions.'}</p></div>
        {page === 'mcps' && native && !demo ? <button className="button primary" aria-expanded={openConnections}
          onClick={() => setOpenConnections(current => !current)}>
          <Icon name={openConnections ? 'close' : 'plus'} size={16} />{openConnections ? 'Close configuration' : 'Configure connections'}
        </button> : null}
        {page === 'activity' ? <button className="button subtle" disabled={!events.length} onClick={() => setExportOpen(true)}>
          <Icon name="download" size={16} />Export summary
        </button> : null}
      </div> : null}
      {page === 'mcps' ? <>
        {!demo && native ? <HarnessStatus routes={graphRoutes} onSetup={configureMcp} /> : null}
        {openConnections && native && !demo ? <div className="workbench-stack">
          <LiveConnection native={native} catalogSync={catalogSync} catalogSyncing={catalogSyncing}
            tools={workspace.tools} sources={sources} onReviewConnection={source => {
              setSelectedKey(''); setCatalogFilters({ ...emptyCatalogFilters, source }); setOpenConnections(false);
            }}
            catalogError={catalogError} onSync={syncCatalogs} onChanged={() => { void reload(); }} onReview={() => {
              const tool = workspace.tools.find(item => item.server_id === 'driftguard-filesystem' && item.tool_name === 'read_text_file');
              if (tool) openReview(tool);
              else { setOpenConnections(false); void reload(); }
            }} />
          {rustEngine ? <div className="workbench-policy">
            <ApprovalSettings /><ProtectionSettings />
            <McpSettings monitoring={monitoring} error={monitoringError} preferences={graphPreferences}
              onPreferences={next => { setGraphPreferences(next); setShowCatalogChecks(null); }}
              onSave={async settings => {
                setMonitoring(await request<MonitoringSettings>({ action: 'set_monitoring_settings', settings }));
                setMonitoringError('');
              }} />
          </div> : null}
        </div> : null}
        {workspace.tools.length ? <div className="review-layout workbench-review">
          <ToolCatalog tools={workspace.tools} matches={filteredTools} sources={sources}
            selected={selectedTool} filters={catalogFilters} onFilter={setCatalogFilters}
            onSelect={tool => setSelectedKey(toolKey(tool))} searchRef={searchRef} />
          <section className="review-workspace" aria-label="Selected tool">
            {selectedTool ? <>
              <div className="workbench-detail-actions"><button className="button subtle" onClick={() => openVersionHistory(selectedTool)}>
                <Icon name="timeline" size={15} />Version history
              </button></div>
              <div key={toolKey(selectedTool)} className="review-pane" role="region" aria-label="Tool description and review" tabIndex={0}>
                {currentReview ? <ReviewPanel review={currentReview} catalogTool={selectedTool}
                  sourceLabel={catalogLabel(selectedTool, sources)} busy={busy} onDecision={action => void decide(action)} />
                  : <div className="loading-evidence" role="status">Reading review evidence…</div>}
              </div>
            </> : <Empty icon="search" title="No matching tools">Change your search or filters to see more tools.</Empty>}
          </section>
        </div> : <section className="panel">
          <Empty icon="connections" title={loading ? 'Reading MCPs…' : 'No MCP tools yet'}
            action={loading ? undefined : native ? 'Configure connections' : 'Explore guided demo'}
            onAction={native ? configureMcp : startDemo}>Connect a server to review its tools.</Empty>
        </section>}
      </> : null}
      {page === 'activity' ? <div className="workbench-stack">
        {!demo && rustEngine ? <>
          <Sentinel initialCallId={activityCallId} calls={sentinelCalls} routes={graphRoutes ?? []} onRefresh={() => setSentinelRefresh(value => value + 1)} />
          <McpActivity engineConnected={engine.connected} engineVersion={engine.version} sources={sources}
            showChecks={showCatalogChecks ?? graphPreferences.showChecks} onShowChecks={setShowCatalogChecks}
            onHistory={(source, tool) => openVersionHistory({ server_id: source, tool_name: tool })} />
          <section className="panel workbench-audit"><AuditCheck /></section>
        </> : null}
        <section className="panel workbench-audit" aria-label="Audit records">
          <h2>Audit records</h2>
          {activityTool ? <div className="activity-toolbar">
            <strong>{activityTool.tool_name} · {activityTool.server_id}</strong>
            <button className="button subtle" onClick={() => setActivityTool(null)}>Clear tool filter</button>
          </div> : null}
          <div className="activity-toolbar">
            <label className="search-field"><Icon name="search" size={16} />
              <input ref={searchRef} aria-label="Search security activity" placeholder="Search audit records…" value={query} onChange={event => setQuery(event.target.value)} />
            </label>
            <label className="filter-label">Event <select value={activityFilter} onChange={event => setActivityFilter(event.target.value)}>
              <option value="all">All events</option><option value="definition_changed">Definition changes</option>
              <option value="approve">Approvals</option><option value="quarantine">Quarantines</option><option value="deny">Denials</option><option value="observ">Observations</option>
            </select></label>
          </div>
          {events.length ? events.map((event, index) => <Disclosure title={event.event.replaceAll('_', ' ')} key={String(event.id ?? index)} level={3}>
            <p>{event.tool_name ?? 'Workspace'} · {event.server_id ?? 'Local'}</p><p>{formatTime(event.timestamp)}</p>
            {event.tool_name && event.server_id ? <button className="button subtle" onClick={() => openVersionHistory({
              server_id: event.server_id!, tool_name: event.tool_name!,
            })}>Version history</button> : null}
            {event.detail ? <pre>{typeof event.detail === 'string' ? event.detail : JSON.stringify(event.detail, null, 2)}</pre> : null}
          </Disclosure>) : <p className="muted">{query || activityTool || activityFilter !== 'all' ? 'No matching events.' : 'No audit events recorded yet.'}</p>}
        </section>
      </div> : null}
    </main>
    {workspaceMenu ? <Dialog title="Workspace options" onClose={() => setWorkspaceMenu(false)}>
      <p className="dialog-copy">Appearance</p>
      <div className="segmented" role="group" aria-label="Color theme">
        {(['light', 'dark', 'system'] as const).map(option => <button key={option}
          aria-pressed={theme === option} onClick={() => setTheme(option)}>{option[0].toUpperCase() + option.slice(1)}</button>)}
      </div>
      <div className="dialog-actions">
        <button className="button subtle" disabled={loading} onClick={() => { setWorkspaceMenu(false); void reload(); }}>Refresh workspace</button>
        <button className="button primary" onClick={() => { setWorkspaceMenu(false); if (demo) exitDemo(); else startDemo(); }}>
          {demo ? 'Exit demo' : 'Explore guided demo'}
        </button>
      </div>
    </Dialog> : null}
    {versionTarget ? <VersionHistoryDialog target={versionTarget} send={send} onClose={() => setVersionTarget(null)} /> : null}
    {approval ? <Dialog title="Approve this exact version?" onClose={() => { if (!busy) { setApproval(null); setApprovalError(''); } }}>{approvalError ? <div className="error-banner" role="alert"><Icon name="alert" size={18} /><span>{approvalError}</span></div> : null}<div className="approval-context"><span className={`badge ${approval.classification === 'C3' ? 'danger' : 'warning'}`}>{approval.classification ? `${approval.classification} · ${classLabels[approval.classification]}` : 'First observation'}</span><h3>{approval.tool_name}</h3><p>This trusts the observed definition for <strong>{approval.server_id}</strong>. Future changes are evaluated against this approval.</p><p className="small muted">Approval is not a verification of server runtime behavior. Review the source and requested capabilities independently.</p><code>{approval.sha256}</code></div><div className="dialog-actions"><button className="button subtle" disabled={busy} onClick={() => setApproval(null)}>Cancel</button><button className="button primary" disabled={busy} onClick={() => void decide('approve')}>{busy ? 'Saving…' : demo ? 'Approve fixture version' : 'Approve reviewed version'}</button></div></Dialog> : null}
    {visibleAsk ? <AskPrompt ask={visibleAsk} waiting={engine.asks.length} busy={askBusy} error={askError} onAnswer={(ask, answer) => void answerAsk(ask, answer)} onLater={() => { setAskError(''); setDismissedAsks(current => [...current, visibleAsk.id]); }} /> : null}
    {exportOpen ? <Dialog title="Export an audit summary" wide onClose={() => setExportOpen(false)}><p className="dialog-copy">This summary includes event types and timestamps. Definitions, arguments, reasons, identities, and event details are omitted. Inspect it before sharing.</p><textarea className="export-preview" readOnly value={safeAuditExport(events, !!demo)} aria-label="Audit summary preview" /><div className="dialog-actions"><button className="button subtle" onClick={() => setExportOpen(false)}>Close</button><button className="button primary" onClick={() => downloadText('driftguard-audit-summary.json', safeAuditExport(events, !!demo))}><Icon name="download" size={15} />Download JSON</button></div></Dialog> : null}
  </div>;
}
