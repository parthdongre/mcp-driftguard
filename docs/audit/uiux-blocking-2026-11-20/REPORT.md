# UI/UX and MCP blocking review

20 November 2026 · Local Mac · Source baseline ac6acc2 plus the test additions in this entry.

The routed gateway blocking tests pass. The review found usability friction around
approval evidence and route naming. A read-only check on this Mac found both system
policy files absent, so whole-client enforcement remains a deployment acceptance gate.

## Scope and checks

- Fresh production UI build, 50 frontend unit tests, 136 Rust unit tests and all
  integration targets passed.
- All 51 browser checks passed using real Rust gateways through the test IPC
  adapter. Automated accessibility checks reported zero violations in sampled states.
- The browser run uses temporary client configuration, test policy files and
  harmless fixture tools. It does not launch real Codex or Cursor clients.
- This audit captures the desktop frontend in Chromium. It does not certify the
  packaged native WebView, VoiceOver, Windows/Linux or live managed service blocking.
- The shared-block integration test uses two simultaneous gateway sessions and a
  provider invocation log. Both manual and adaptive shared blocks leave the log at
  the two successful initial calls despite further attempts on both routes.

## Flow and screenshots

### 1. Review a pending tool

**Health — Functional pass, usability improvement needed.** The pending state and action buttons are visible. Purpose and input contract are collapsed while approval is available. Expand the purpose and key requested capabilities for the first review so the reviewer sees the facts supporting the decision.

![1. Review a pending tool](/Users/parthdongre/Documents/ChatGPT/EDI - MCP Guard/mcp-driftguard/docs/audit/uiux-blocking-2026-11-20/01-pending.png)

### 2. Approve the exact version

**Health — Pass.** The success notice and Approved state agree. The approved tool completes a real gateway call. The initial unchanged summary includes “Only spacing or ordering changed” even when the approved definition is identical; clarify the distinction in future copy.

![2. Approve the exact version](/Users/parthdongre/Documents/ChatGPT/EDI - MCP Guard/mcp-driftguard/docs/audit/uiux-blocking-2026-11-20/02-approved.png)

### 3. Stop the managed server and inspect the denial

**Health — Pass.** A direct call returns server_stopped. The selected call shows Denied, Withheld before dispatch and the server-stop reason. Resuming restores an eligible call route. The evidence includes the historical version and current policy separately.

![3. Stop the managed server and inspect the denial](/Users/parthdongre/Documents/ChatGPT/EDI - MCP Guard/mcp-driftguard/docs/audit/uiux-blocking-2026-11-20/03-server-stopped.png)

### 4. Block the tool across gateway routes

**Health — Pass, scope wording can improve.** The UI reports Blocked, disables approval and offers an unblock action. Discovery hides the tool and a direct tools/call request returns tool_blocked. Source labels such as gateway:codex:driftguard-sample are technical and sit alongside a second read_sample catalog entry. Label managed and catalog-only entries explicitly.

![4. Block the tool across gateway routes](/Users/parthdongre/Documents/ChatGPT/EDI - MCP Guard/mcp-driftguard/docs/audit/uiux-blocking-2026-11-20/04-tool-blocked.png)

### 5. Unblock and attempt another call

**Health — Pass.** The UI says to review the current version and displays Needs review. The tool stays absent from discovery, and a direct call returns version_not_approved. The repeated review is part of the current authorization behavior.

![5. Unblock and attempt another call](/Users/parthdongre/Documents/ChatGPT/EDI - MCP Guard/mcp-driftguard/docs/audit/uiux-blocking-2026-11-20/05-unblocked-pending.png)

### 6. Reapprove and call successfully

**Health — Pass.** The exact-version approval dialog completes, the tool returns the fixture response, and the interface returns to Approved. This completes the recovery workflow through the normal UI.

![6. Reapprove and call successfully](/Users/parthdongre/Documents/ChatGPT/EDI - MCP Guard/mcp-driftguard/docs/audit/uiux-blocking-2026-11-20/06-reapproved.png)

## Prioritized remaining work

1. **P1 — Complete installed-client enforcement acceptance.** Neither
   `/etc/codex/requirements.toml` nor the Claude Code managed MCP policy exists on
   this Mac. Verify installed policies, an allowed call, a blocked call with an
   upstream counter, and service-down behavior from fresh real client sessions.
   This task used read-only status checks and temporary test configurations.
2. **P1 — Connect the desktop review to the managed service authority.** The current
   system-enforcement note explains that the managed gateway keeps separate approvals.
   Implement authenticated service-state inspection and scoped review/block commands
   so the UI identifies the authority a decision will change. The service retains
   authorization and audit checks. This needs a separate security design.
3. **P2 — Put approval evidence and scope in view.** Expand the initial purpose and
   requested capabilities, distinguish managed routes from catalog-only sources,
   and explain the effects of Deny, Quarantine and Block across harnesses in place.
   Step 1 and step 4 show the present friction. Test the revised flow with users.
4. **P2 — Finish native and platform acceptance.** Run VoiceOver tasks, actual native
   interactions at different display scaling, and Windows/Linux checks. Zero automated
   findings in these browser states covers a limited set of accessibility conditions.
5. **Release and research — Complete signing/notarization and trusted update checks,
   independent security review, and the human annotation/evaluation protocol before
   making production-release or publication-grade performance claims.**

## Test changes made during this review

The browser regression now verifies exact tool_blocked and version_not_approved
reasons, then reapproves through the UI and asserts a successful response. It saves
all six flow states. An initial version reused RPC IDs from earlier permission
scenarios and stalled. Unique IDs fixed the test, and a 30-second response deadline
now turns such test-driver problems into explicit failures. Production code was
unchanged in this review.

The complete browser result is in [browser-check.json](browser-check.json).
The shared block provider-counter assertions are in
`rust-version/tests/stdio_catalog.rs::shared_block_denies_calls_from_two_running_harness_routes`.
The UI recovery flow is in `desktop/scripts/browser-check.mjs`.
