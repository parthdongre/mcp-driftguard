# DriftGuard frontend development program

**Goal.** Ship a compact frontend with three tabs, **Graph**, **MCPs**, and
**Activity**. Keep the basic operator controls in the app. Target 120 FPS
during active interaction on verified 120 Hz displays.

**Architecture.** Keep Tauri, React, and TypeScript for the desktop. Use the
Rust engine for configuration, policy enforcement, and audit state. The
frontend displays those records and submits explicit operator decisions.
Keep Rune as an engineering baseline and place new renderer trials under
experiments.

## The three tabs

| Tab | What it shows and does |
| --- | --- |
| **Graph** | Shows clients, routes, MCP servers, connections, and protection status. Supports pan, zoom, fit, search, and a keyboard-accessible route list. Selecting a node can open its matching MCP entry. |
| **MCPs** | Shows a searchable server and tool list. Use the selected server's configuration panel to add, edit, or test a connection. An inline review shows the relevant definition or changed fields, followed by Approve, Block or Unblock and the affected scope. |
| **Activity** | Combines call history, version history, and audit entries in one timeline. Filter by server, tool, or outcome. Selecting a record shows the historical decision, delivery, retained definitions, and audit references. Audit verification and export live here. |

Call-time permission requests open a compact dialog from any tab. Show the
tool, route, safe argument summary, requested scope and expiry. The operator
can allow the requested scope or deny it. Keep connection settings and tool
decisions contextual inside MCPs. The frontend is limited to these three
views and their panels and dialogs. Installer, research, diagnostics, and
bulk administration remain separate operational tools.

## Visual design

Use a single compact top bar with the DriftGuard mark, three navigation
labels, and the current workspace and connection state. Give the rest of the
window to the selected view. Use the Claude Code reference for typography,
restraint, and keyboard behavior. DriftGuard's visual identity comes from
its topology canvas, route states, and evidence comparisons.
[Claude Code desktop workflows](https://code.claude.com/docs/en/desktop)

| Element | Design specification |
| --- | --- |
| Spacing | Start with a 4 px grid and use 8, 12, 16, 24, 32 and 48 px steps. Desktop content has 32 px outer gutters and 24 px between panes. Give detail sections 24 px padding and readable text a 68-character line measure. Use 20 px gutters at compact widths. |
| Type | Instrument Sans for interface text, 14 px body with 21 px line height, and 30–36 px page titles. Source Serif for selected detail headings. IBM Plex Mono for digests, identifiers, schema and aligned timestamps at 12 px or larger. |
| Color | Light mode uses warm off-white `#F7F8F6`, white surfaces, ink `#161B20`, and teal `#00616B`. Dark mode uses charcoal `#11171C`, elevated surfaces `#1A242C`, text `#E7EDF0`, and teal `#69DFD3`. Keep red and amber for named states. |
| Surfaces | Use 1 px dividers and 12–16 px radii for major panels. Use shadow for modal or floating controls. Give selected rows a soft tint and a leading rule. Focus uses an independent high-contrast outline. |
| Controls and motion | Use consistent line icons, 44 px activation areas for touch layouts, and tidy alignment. Keep panel transitions to 120–160 ms using opacity and translation. Show selection and pending feedback immediately. Respect reduced motion and avoid continuous animation on idle surfaces. |

### Details by view

- **Graph** gets the largest surface. A faint dot grid gives a sense of scale.
  Route lines use restrained curves, and selecting a node highlights only its
  connected paths. Distinct icon shapes identify clients, gateways, and MCPs.
  Put zoom and fit in a small anchored control group. Show route details in a
  slim panel on selection so empty space belongs to the graph.
- **MCPs** uses roomy, two-line server rows with a clear status label and
  small route metadata. On wide screens, use a 320–360 px list and a generous
  reading pane separated by a quiet divider. Place configure, approve, and
  block controls with the selected item and its exact scope. Give definition
  changes comfortable line spacing, labeled before/after sections, and
  selectable monospace values.
- **Activity** uses date groups, a subtle vertical timeline, aligned time
  labels, and small icons for call, change, and audit events. The receipt
  panel opens with the decision and delivery, then reveals exact versions
  and evidence as needed. Keep historical decision and current eligibility
  visibly distinct.
- **Permission dialog** uses one readable column, a clear tool and route
  heading, and separated scope and decision controls. Show the expiry as
  text without a continuously animated timer.

At widths below 1,100 px, use list-first layouts with a focused detail pane or
stacked content. Preserve the selected row and its scroll position on return.
Check macOS and web layouts at 1,440 and 900 px, the mobile layout at 390 px,
and 200% text or zoom without clipped labels or inaccessible actions.
Contrast-check text and semantic controls in light and dark mode. Verify
named controls, keyboard focus, and spoken states on native devices.
[WCAG 2.2](https://www.w3.org/TR/WCAG22/)

## Frontend and backend responsibilities

| Workflow | Frontend | Backend |
| --- | --- | --- |
| Configure MCPs | A server form in MCPs with connection test and save feedback. | Validate configuration, run discovery, store credentials through the existing credential store, and report route status. |
| Approve or block tools | An inline review and explicit scope confirmation in MCPs. | Check the exact definition hash and revision, enforce the decision, and record the outcome. |
| Answer a permission prompt | A dialog with allow and deny choices and expiry feedback. | Validate the pending request, scope and expiry. Apply the existing unanswered-request policy. |
| Inspect history and audits | A filtered Activity timeline and selected record panel. | Return bounded, redacted records. Verify the audit chain and generate exports through the existing engine operations. |

Reuse the existing allowlisted Tauri bridge and Rust validators. Preserve the
distinction between local workspace and system-managed approvals. If managed
writes are unavailable through the current authenticated path, show the
managed scope and its CLI handoff in context. Add direct managed actions only
when server-side authorization is in place. A future mobile or web companion
starts with the same three tabs and read-only data until its authenticated
management API supports the corresponding actions.
[Managed gateway commands](../../MANAGED_CODEX.md) · [WorkOS integration brief](../../RUNE_AND_WORKOS.md#workos-for-managed-gateway-operators)

## Framework assignments

Put the trials under `experiments/frontend-renderers/`, pin dependencies per
project, and use the same graph, MCP list, and selected activity fixture. Compare one
shared interaction per framework first. Continue full hardware tracing with the
leading candidates. Production clients all use the same three-tab design.

| Framework | Role |
| --- | --- |
| Tauri | Production desktop at `desktop/`. Preserve its packaging, narrow native bridge, and existing native WebViews. [Tauri process model](https://v2.tauri.app/concept/process-model/) |
| Rune | Existing native reference at `experiments/rune-sentinel/`. Use its frame timing and list implementation to benchmark the new frontend fixture. Its separate evidence viewer remains an engineering tool after the transition. |
| GPUI / GPUI Kit | Main native challenger in `experiments/frontend-renderers/gpui/`. Test input-to-frame pacing in Graph and keyboard selection in the MCP list. [GPUI](https://gpui.rs/) · [GPUI Kit](https://github.com/longbridge/gpui-kit) |
| Dioxus | Compare web, desktop, iOS and Android in `experiments/frontend-renderers/dioxus/`. First candidate for the read-only web and mobile pilot in `operator-ui/`. [Dioxus](https://dioxuslabs.com/) |
| Leptos | Web/Wasm comparison in `experiments/frontend-renderers/leptos/`. Measure updates to one server row under a live status burst. [Leptos](https://leptos.dev/) |
| Yew | Web/Wasm comparison in `experiments/frontend-renderers/yew/`. Compare payload size, list updates, and keyboard behavior. [Yew](https://yew.rs/) |
| Iced | Native list/state comparison in `experiments/frontend-renderers/iced/`. [Iced](https://iced.rs/) |
| egui | Immediate-mode graph and idle redraw comparison in `experiments/frontend-renderers/egui/`. [egui](https://github.com/emilk/egui) |
| Slint | Declarative list, theming, and keyboard comparison in `experiments/frontend-renderers/slint/`. Check distribution terms before shipping. [Slint](https://slint.dev/) · [Slint licensing options](https://slint.dev/pricing) |

Keep one renderer per production surface. Consider a native replacement when
it reaches the 120 Hz target on a platform where Tauri falls short, or improves
p95 frame interval, median startup, or settled RSS by at least 20% in five
paired runs, with behavior and accessibility parity.

## 120 FPS acceptance

At 120 Hz, the presentation budget is **8.33 ms per refresh**. Aim for one
delivered frame per refresh when scrolling MCPs or Activity and panning or
zooming Graph.
At 60 Hz, pace to the 16.67 ms refresh budget. Idle views render on change and
honor system refresh and reduced-motion preferences.

| Measurement | Release target |
| --- | --- |
| Presentation pacing | At least 99% of expected refresh slots met during scripted continuous gestures at verified fixed 120 Hz. Record p95/p99 intervals, missed slots, and hitches. Publish the verified tier per platform. |
| UI-thread work | p95 at or below 6 ms during the same gestures. Measure CPU, compositor and GPU time separately when available. |
| Interaction | p95 at or below 50 ms from local input to a paint opportunity for selecting a node or expanding a server. Give immediate input feedback when a read is pending. |
| Idle and fallback | No app-driven continuous redraw over a 60-second idle check. Test 60 Hz, reduced motion, display migration and constrained hardware. |
| Resource consumption | Record first/repeat startup, settled RSS and archive footprint. Investigate regressions over 10% against a matched baseline before release. |

Use five 30-second release runs per gesture with one warm-up. Record hardware,
OS, scale, power settings, actual refresh rate, build ID and fixture hash.
Replay a graph of 1,000 nodes and 2,000 edges, 10,000 MCP list rows acquired in
bounded pages, and a 20-event/second status burst. Count missed refresh slots
only during the gesture. Capture native presentation traces on reference
macOS, Windows and Linux hardware. Browser timelines and animation-frame
callbacks diagnose work and provide scheduling endpoints. They complement the
presentation traces. If a WebView tops out below 120 Hz, publish the verified
tier and test the strongest native candidate on that surface. Qualify web and
mobile independently on real hardware.
[Apple Instruments](https://developer.apple.com/documentation/xcode/improving-app-responsiveness) · [PresentMon](https://github.com/GameTechDev/PresentMon) · [Web animation callbacks](https://developer.mozilla.org/en-US/docs/Web/API/Window/requestAnimationFrame) · [Previous workflow measurements](../../RUNE_AND_WORKOS.md#apple-silicon-preview-measurements)

## Repo placements and engineering sequence

### 1. Verify the existing operator workflows

- [ ] Inventory the existing operations in `desktop/src/bridge.ts`,
  `desktop/src-tauri/src/lib.rs`, and `rust-version/src/review.rs`. Reuse the
  current configuration, approval, block, prompt and audit handlers.
- [ ] Add focused tests for stale approvals, block and reapproval, expired
  prompts, audit export, and scope labeling under the local and managed
  gateways. Preserve the Rust decision authority as the UI moves.

### 2. Consolidate the desktop shell

- [ ] Build the spacing, typography, surface and motion tokens in
  `desktop/src/style.css` and apply them across the three views. Capture
  light and dark screenshots of Graph, MCPs, Activity, and the permission
  dialog. Include a dense graph, a long list, and a compact viewport so the
  visual review covers working screens.

- [ ] Reduce `desktop/src/App.tsx` to Graph, MCPs, and Activity. Reuse
  `desktop/src/ConnectionGraph.tsx` for Graph. Combine the relevant parts of
  `GatewayServers.tsx`, `ToolCatalog.tsx`, `ReviewPanel.tsx`, and the settings
  components into a contextual MCPs panel.
- [ ] Combine the relevant parts of `Sentinel.tsx`,
  `SentinelCallEvidence.tsx`, `McpActivity.tsx`, and `Timeline.tsx` in Activity.
  Keep separate labels for historical decision and current eligibility.
  Keep `AskPrompt.tsx` available across the shell and preserve modal focus.
- [ ] Use bounded readers and typed decision requests in `desktop/src/bridge.ts`
  and `desktop/src/types.ts`. Keep the webview action allowlist narrow and
  validate all mutations in Rust. Keep credentials out of list and history
  read models.
- [ ] Update `desktop/scripts/browser-check.mjs` and `desktop/tests/` to cover
  exactly three destinations, keyboard use, scoped confirmation, stale
  responses, and the complete connect, approve, call, block and audit flow.
  Have Rune exercise the same evidence fixtures independently during evaluation.

### 3. Optimize and compare renderers

- [ ] Add a shared fixture manifest, seed generator and results runner in
  `experiments/frontend-renderers/`. Capture a Tauri and Rune baseline first
  and give each additional comparison one working day.
- [ ] Profile before tuning. Keep stable row IDs, virtualize long lists without
  losing focus, preserve selection across refreshes, and avoid formatting
  offscreen rows. Cache graph geometry and update transforms at display
  cadence. Measure layout work before moving it to a worker.
- [ ] Bound events and pages at the acquisition layer. Detect stream gaps and
  re-read affected visible records. Keep backend calls out of rendering,
  keep bridge types strict, and test reconnect and event ordering.
- [ ] Save the hardware and benchmark manifest and trace summaries under
  `docs/audit/frontend-performance/`. Exit with one result or documented
  build blocker for each comparison and a qualified desktop refresh matrix.

### 4. Web, mobile, and rollout

- [ ] Build the same three views in read-only mode for the Dioxus pilot, starting
  with synthetic data. Connect a scoped backend read API after identity and
  authorization are verified. Test resizing, keyboard use, dynamic text
  sizing, VoiceOver, TalkBack, and offline data freshness.
- [ ] Ship a signed desktop preview after native keyboard and screen-reader checks, scoped IPC,
  in-app operator workflows, and high-refresh checks pass. Verify rollback to
  the existing build with the same workspace and audit history.
- [ ] Run `cargo test --locked --manifest-path rust-version/Cargo.toml` from the
  repo root. From `desktop/`, run `npm test`, `npm run build`, and the existing
  Rust-backed browser check with `DRIFTGUARD_TEST_RUST_ENGINE`. Verify the
  bundles on the intended platforms and check the in-app workflows with a disposable workspace.
  [Cross-platform testing guide](../../CROSS_PLATFORM_TESTING.md)
