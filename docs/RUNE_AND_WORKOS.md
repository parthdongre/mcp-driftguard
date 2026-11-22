# Rune, VoiceOver and WorkOS

## Rune adoption

Start with Sentinel as a read-only native screen. The existing
`experiments/rune-sentinel` crate uses a pinned Rune revision and an existing
synthetic receipt fixture. A dedicated CI workflow builds and retains the macOS
preview so it can be evaluated independently of the current desktop release.

1. The Rust engine's `sentinel-preview` command supplies a versioned, read-only
   snapshot of the latest eight calls from an existing local review database. Rune
   and Tauri share the receipt and validated audit references. Rune presents call
   selection, empty history, read failures, and eligibility at snapshot time.
   See the [preview launch instructions](../experiments/rune-sentinel/README.md).
2. The Rust macOS package builds the pinned companion for the same architecture
   as the desktop and engine. Use **MCP graph → Call history → Open native
   preview**. The main window starts one companion process with the desktop's
   bundled engine and current workspace. Close the companion to reload the snapshot
   on the next launch.
3. Compare renderer startup, memory, package size and spoken navigation before
   expanding rollout. Approval and blocking remain in the current desktop.

Developers can build the macOS app with `npm run desktop:package:rust -- --bundles app`
from the desktop directory. Add `--target universal-apple-darwin` for both slices
and install both target libraries for the desktop Rust toolchain and Rune's pinned
toolchain. The ZIP and DMG build scripts stage and sign the app in a temporary
directory so Finder metadata on synced workspaces does not interfere with signing.

Rune's upstream repo is MIT licensed. Preserve its copyright and license notice
in copied files and check notices for any vendored dependencies before including
them in an artifact. Keep the existing pinned dependency for shared framework
components and copy small upstream components when local ownership is needed.
ARTEX publishes its source under AGPL-3.0. DriftGuard currently carries a
proprietary license. Direct ARTEX code reuse needs a licensing decision for the
combined distribution or separate permission from its rights holders. The
existing implementation uses ARTEX's defensive evidence-linking design.
[Rune](https://github.com/anomalyco/rune) · [ARTEX](https://github.com/BaaRai/ARTEX)

## Apple silicon preview measurements

Measured the packaged executables on macOS 27.2.1 using a disposable review
store with seven recorded calls. After one warm-up round, nine interleaved
runs measured process wall time through exit and peak resident memory. The
Rune runs rendered a headless frame, wrote the accessibility tree, and checked
that it contained the expected decision and evidence. The workspace run also
started the engine to read its snapshot.

| Operation | Median wall time | Observed range | Median peak RSS |
|---|---:|---:|---:|
| Rust engine snapshot | 5.43 ms | 5.32–5.78 ms | 8.70 MiB |
| Rune fixture render | 26.80 ms | 23.69–30.26 ms | 29.94 MiB |
| Rune workspace render | 28.47 ms | 24.73–29.90 ms | 30.62 MiB |

The Rune executable and MIT notice account for 28.37 MiB uncompressed and
11.88 MiB of compressed entries in the 27.04 MiB Apple silicon preview ZIP.
The first engine invocation took 621.18 ms and was excluded as the designated
warm-up. Rune RSS covers its own process. The snapshot engine was measured
separately.

A follow-up measured seven first-and-repeat pairs per operation. Each pair
started from a separately extracted copy of the signed ZIP, used the same
seven-call store, and immediately repeated the command on the same executable.
Extraction time was outside the measurement. The order of the operations
alternated each round.

| Operation | First launch median (range) | Repeat median (range) |
|---|---:|---:|
| Rust engine snapshot | 252.59 ms (238.54–565.48 ms) | 10.26 ms (9.62–11.15 ms) |
| Rune workspace render | 305.83 ms (289.82–629.83 ms) | 34.70 ms (33.53–36.89 ms) |

Every snapshot returned the expected records and every render exposed the
selected call and audit references in the accessibility tree. These results
measure newly extracted copies on a running macOS session. They leave the
cause of the first-launch delay and post-reboot startup open.

### Interactive memory

On the same Apple silicon Mac, the signed validation build showed the latest
receipt in Tauri from the seven-call store. Measured nine samples with Tauri
open, then nine after clicking **Open native preview**. The Tauri group includes
the desktop process and the three WebKit processes that appeared at launch and
exited with it. Rune is the companion process launched by the desktop.

| Open windows | Tauri and WebKit median RSS | Rune median RSS | Median summed RSS |
|---|---:|---:|---:|
| Tauri | 242.34 MiB | — | 242.34 MiB |
| Tauri and Rune | 230.17 MiB | 97.25 MiB | 327.42 MiB |

This is one validation session. Focus changed when Rune opened. Summed RSS can
count shared pages more than once. These samples cover settled windows and
provide no interactive startup timing.

A follow-up removed a fixed 150 ms wait in Tauri's selected-receipt fetch.
A browser check with controlled responses verified that the fetch starts
without the timer and that changing rows clears evidence from the previous
selection.

### Interactive receipt loading

A signed validation build used the current desktop frontend, native WebKit,
and the packaged Rust engine. A test-only script timed ten clicks alternating
between the two newest calls in the seven-call workspace. The graph and call
list were already open. The first endpoint was the insertion of the expected
historical decision receipt in the DOM. The second endpoint was the second
animation-frame callback after insertion, which gives WebKit a paint
opportunity.

| Endpoint | Median | Observed range |
|---|---:|---:|
| Click to receipt in the DOM | 10 ms | 9–11 ms |
| Click to second animation frame | 39 ms | 33–40 ms |

These samples cover receipt selection in the running desktop. A paint
opportunity is a browser-side marker.

### Tauri startup to Call history

A signed validation app was launched five times on Apple silicon, with a
fresh desktop process each time and the same seven-call workspace. Measured
from the launcher immediately before spawning the app to the appearance of all
seven call rows in WebKit, then to the second animation-frame callback. The
first run used a freshly built validation copy and the next four reused it.

| Endpoint | First launch | Median of four repeats | Repeat range |
|---|---:|---:|---:|
| Process launch to all seven rows | 1,008 ms | 494 ms | 493–499 ms |
| Process launch to second animation frame | 1,029 ms | 519 ms | 514–522 ms |

This measures the desktop graph and call list in a running macOS session.

### Rune native startup

A separately signed validation build used Rune's native frame callback. Five
launches loaded the same seven-call workspace through the packaged Rust engine.
Each first drawn frame contained all seven call rows and the selected call's
audit references.

| Endpoint | First launch | Median of four repeats | Repeat range |
|---|---:|---:|---:|
| Process launch to Rune evidence frame | 732 ms | 115 ms | 109–121 ms |

These are native workflow measurements. Rune opens a dedicated call-evidence
window. Tauri also initializes the graph, activity, and its WebKit process set.
Rune reports a drawn frame, and Tauri reports DOM insertion and an
animation-frame callback. Physical display timing remains unmeasured.

## Manual VoiceOver review

Use disposable review stores and the same cases in the Tauri and Rune builds.
Record build identifier, macOS version, input method, observed announcements,
and any failure to complete a task.

| Task | Expected evidence |
|---|---|
| Find the call history and select a call | VoiceOver announces the heading, call label, outcome, and selection state. |
| Explain a blocked call | The historical decision, reason, and upstream delivery are understandable in reading order. |
| Compare definitions | The disclosure announces its state, opens with the keyboard, exposes both headings and schema content, and retains focus when closed. |
| Explain current eligibility | An approved version on a stopped or offline gateway has a label distinct from a version awaiting approval. |
| Review and block in the shipping UI | The operator can identify the route and action scope, complete or cancel the action, and locate the resulting status. |
| Recover after an error or empty result | Focus stays usable and the feedback gives a clear next action. |

Run the comparison at the normal window width and at the supported narrow
width. Headless semantic-tree and keyboard checks provide regression coverage.
The manual review verifies the spoken experience.

On macOS 27.2.1, VoiceOver was enabled through System Settings for a disposable
workspace. The live macOS accessibility tree reflected call selection and both
definition headings, but the comparison button kept its collapsed name after
expansion. The fix shares the visible and accessible labels, and the keyboard
regression checks the name and focus after opening and closing. VoiceOver was
restored to off. The session could not observe spoken announcements or the
rotor, so those checks are pending.

## WorkOS for managed gateway operators

Use WorkOS AuthKit for organization-scoped operator sign-in for the managed
gateway. The integration belongs on the management interface for people who
review, approve and block tools. Preserve the existing client routing and OS
administrator commands during rollout. [WorkOS AuthKit](https://workos.com/docs/authkit)

1. Provision a staging WorkOS organization and public client. Use hosted sign-in
   and the device authorization flow for a packaged desktop client. Store
   session credentials in the OS credential store. [WorkOS CLI Auth](https://workos.com/docs/authkit/cli-auth)
2. Implement a narrowly scoped management API. On every request, validate the
   token signature against the configured WorkOS keys and check the issuer,
   audience or client binding appropriate to the token type, expiry,
   organization and operator permissions. Bind organization-to-workspace access
   explicitly. Start with read-only tool state. [WorkOS sessions](https://workos.com/docs/authkit/sessions) · [WorkOS roles](https://workos.com/docs/authkit/roles-and-permissions)
3. Add exact-version approval and scoped block/unblock. Resolve the route
   server-side, check the expected hash and revision, and record the acting user,
   organization, decision and outcome in the gateway's audit trail. The MCP
   caller credential and the operator session serve distinct endpoints.
4. Verify wrong-organization, expired-session, missing-role and stale-version
   cases before exposing mutation controls. Validate identity and role changes
   against staging. Evaluate WorkOS audit export only after deciding which
   metadata is approved for transfer.

A WorkOS environment, client configuration, and test operator roles are needed
for end-to-end AuthKit verification. This plan adds no live WorkOS provisioning.
