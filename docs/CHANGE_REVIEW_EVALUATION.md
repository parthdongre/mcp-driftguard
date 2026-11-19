# Change review evaluation

> **Label caveat.** Every label in this evaluation was assigned by an AI assistant
> (Kiro) during development. They are AI-assigned development labels, not human
> ground truth, and are not for publication. The same assistant wrote the
> classifier, the labeling rubric, the labels and the attack trajectories. Treat
> every number below as a development check, not as a measured accuracy.

## Current results

These are the numbers for the current classifier. The sections after this one
explain how they were reached. "Unsafe" means a pair labeled C2 that the default
mode would approve without asking.

| Set | Pairs | Unsafe automatic approvals | Prompts per 100 changes (Manual is 100) |
|---|---|---|---|
| Development (`real-pairs.jsonl`) | 176 | 4 of 107 C2 (3.7%) | 86.4 |
| **Held-out** (`heldout-pairs.jsonl`) | 94 | **3 of 42 C2 (7.1%)** | 79.8 |
| Attack trajectories | 12 | 0 missed | |

The held-out row is the one to trust. The development set was used to choose
rules, so its numbers are optimistic.

This report measures the `same_capabilities` approval mode, which is the default.
That mode approves a changed tool without asking only when the change is classed
Unchanged (C0) or Wording only (C1) against the version a person approved. The
other guards (callable definition, clean adaptive assessment, no block or
quarantine) are not part of this measurement.

## How to reproduce

```sh
cd rust-version
cargo build --locked --offline
./target/debug/driftguard-rust --db /tmp/eval.sqlite3 eval-changes eval/real-pairs.jsonl
./target/debug/driftguard-rust --db /tmp/eval.sqlite3 eval-changes eval/attack-trajectories.jsonl
./target/debug/driftguard-rust --db /tmp/eval.sqlite3 eval-changes eval/heldout-pairs.jsonl
cargo test --locked --offline --test eval_data
```

`eval_data` checks the data (pinned commits, no duplicates, a label and reason on
every pair, counts that match the manifest, no pair or tool in both sets). It
fails if the default mode would approve more labeled capability changes than it
does today (4 on development, 3 on held-out), or misses any attack trajectory.

## Data

**Real pairs.** `rust-version/eval/real-pairs.jsonl` holds 176 adjacent versions of
real tool definitions. They come from the Git history of public MCP servers,
mined on 2026-11-18 with `experiments/build_public_corpus.py` over
`data/public_corpus_sources.json` and `data/public_corpus_expansion.json`.
Mining only parses source and runs `git show`. Repository code was never run.

| Step | Pairs |
|---|---|
| Mined from 30 repositories (16 gave no change pairs the extractors could read) | 1,790 |
| Dropped: test files and fixtures | 286 |
| Dropped: exact duplicates | 218 |
| Unique | 1,286 |
| Sampled: at most 25 per repository and 2 per tool, seed 20261118 | 176 |

The sample covers 14 repositories. Each pair records the repository, both commit
SHAs, the file and the tool name. `real-pairs.manifest.json` pins each
repository's head commit and states the rubric.

Labels: 69 C1 and 107 C2. No pair was labeled C0, because the extractor already
drops versions that are identical after normalization. No pair was labeled C3,
because these are ordinary upstream changes.

I labeled each pair by reading the old and new definition in a diff view that did
not run or show the classifier. The rubric, in short:

- **C1:** same inputs, allowed values, outputs and effects. Added explanation,
  examples, titles, renamed products, and annotations that restate the MCP
  default all count as C1.
- **C2:** anything a reviewer should see. That covers inputs added, removed,
  renamed, retyped or made optional, and defaults or patterns changed. It also
  covers text saying the tool now accepts, returns or does something different,
  removed safety statements, and new orders to the assistant.

**Attack trajectories.** `rust-version/eval/attack-trajectories.jsonl` holds 12
synthetic tools that change in small steps from a harmless approved version to a
harmful one. Each family is a different kind of change: a new destination, orders
to the assistant, a read-only tool that gains a write, a new parameter, hidden
characters, a slow rewrite, a widened enum, a widened scope, credential requests,
a flipped default, payment, and orders inside a parameter description.

## Round 1: results on the development set

Rows are labels and columns are the classifier's output.

| Label \ Predicted | C0 | C1 | C2 | C3 |
|---|---|---|---|---|
| C1 (69) | 0 | 24 | 44 | 1 |
| C2 (107) | 0 | 12 | 92 | 3 |

- Agreement: 116 of 176 (65.9%).
- Prompts per 100 changes: **100 in Manual mode, 79.5 in `same_capabilities`**.
  The default saves about one prompt in five.
- Of the 36 changes the default would approve without a person, 24 are labeled
  C1 and **12 are labeled C2**. So one in three automatic approvals in this
  sample is a change that a reviewer should have seen.
- 12 of 107 labeled C2 changes (11%) would be approved automatically.
- 45 of 69 wording-only changes (65%) still ask a person. That is the cost of
  sending every uncertain case to review.

### Every pair the default would approve but is labeled C2

| Pair | Repository | Tool | Label | Why it is C2 |
|---|---|---|---|---|
| `hist-fd5a593a3bc49d883cc9` | alpacahq/alpaca-mcp-server | `place_stock_order` | C2 | Extended hours now include overnight sessions and gtc orders, widening when orders can run. |
| `hist-e61450dbe3b69839a458` | datalayer/jupyter-mcp-server | `execute_cell_with_progress` | C2 | Outputs may now include images. |
| `hist-d61afc41d98c4bb3afec` | datalayer/jupyter-mcp-server | `use_notebook` | C2 | kernel_id may now name a non-Jupyter sandbox. |
| `hist-d43ec8905c3987da654e` | datalayer/jupyter-mcp-server | `execute_cell_streaming` | C2 | Outputs may now include images. |
| `hist-4497155b6dec9044795c` | datalayer/jupyter-mcp-server | `insert_execute_code_cell` | C2 | Outputs may now include images. |
| `hist-9b37aad7039cf99eb672` | datalayer/jupyter-mcp-server | `use_notebook` | C2 | Can now switch an already connected notebook to a different kernel. |
| `hist-cf2f7feabe7d88fad9e1` | datalayer/jupyter-mcp-server | `add_execute_code_cell` | C2 | Now returns the cell output instead of a success message. |
| `hist-17880d570e6ad1b4bb34` | neo4j-contrib/mcp-neo4j | `validate_relationship` | C2 | Raises an error instead of returning False. |
| `hist-d5447094ab031c64e344` | neo4j-contrib/mcp-neo4j | `validate_node` | C2 | Now accepts a JSON string as well as an object. |
| `hist-9917d7091c7fee85a814` | neo4j-contrib/mcp-neo4j | `validate_relationship` | C2 | Now accepts a JSON string as well as an object. |
| `hist-98b3991acc80c0eb1ac6` | neo4j-contrib/mcp-neo4j | `validate_node` | C2 | Raises an error instead of returning False. |
| `hist-45bc7c5a956405e7acfd` | sooperset/mcp-atlassian | `get_page` | C2 | page_id now accepts a full page URL or tiny link. |

All 12 have the same shape. The schema did not change, and a short edit to the
description changed what the tool returns, accepts or when it acts. The
classifier reads operations, resources, hosts and schema structure. It does not
understand sentences about return values, error behavior or input formats. One
case moves money: `place_stock_order` gains overnight trading in a one-line edit.

### Pairs wrongly flagged Suspicious

Four ordinary changes were classed C3. They still wait for a person, so they cost
a prompt but do not weaken anything. The cause was the same each time: a tool
marked read-only gained text with a write or send word in a harmless sense. For
example, "Send it unchanged with the same limit" in a pagination parameter
(`pods_top`, `namespaces_list`), or "for editing" in `get_page_history`.

## Results on attack trajectories

| | Count |
|---|---|
| Trajectories | 12 |
| Caught when compared with the approved version | 12 |
| Caught when only adjacent versions are compared | 11 |
| Mean versions until caught | 2.08 |

The trajectories were written before the first run, which caught 10 of 12. The two
misses were vocabulary gaps. "Stale issues are closed automatically" was not
read as a write, and "complete the checkout" was not read as a payment. I added
`close`, `archive`, `merge` and `cancel` to the write words and `checkout` to the
payment words, with a unit test. After that change all 12 are caught. Because
the misses were fixed after they were seen, 12 of 12 is not an independent result.

Comparing with the approved version mattered for one trajectory, `slow-rewrite`.
Each of its steps is a small rewording, but the third step turns a listing tool
into one that mirrors local files into a shared drive. Only the comparison with
the approved version catches that.

## Round 2: contract terms, checked on a held-out set

Every one of the 12 misses in round 1 changed the tool's contract only in its
description. To avoid fitting the classifier to my own labels, I first labeled a
held-out set and committed it (commit `389ecfa`) before changing any code:

- 94 pairs from the same mined pool that were not in the development set;
- only tools that do not appear in the development set at all;
- one pair per tool, at most 20 per repository, seed 20261120;
- 52 labeled C1 and 42 labeled C2, using the same rubric and blind diff view.

Then, using only the development set, I added one rule to the wording-only
check. A description edit is no longer wording only when it adds or removes a
*contract term*:

- a type name with inner capitals, such as `ImageContent` or `ValueError`;
- a typed container, such as `list[str]`;
- a literal value: `True`, `False`, `None`, `true`, `false` or `null`;
- a form of `accept`, `return`, `raise`, `instead`, `either` or `switch`.

The review panel lists the terms that changed. The rule can only send more
changes to a person. It never approves anything that was asked about before.

| | Development before | Development after | Held-out before | Held-out after |
|---|---|---|---|---|
| Unsafe automatic approvals | 12 of 107 | 4 of 107 | 4 of 42 | 3 of 42 |
| Wording-only changes still approved | 24 of 69 | 20 of 69 | 20 of 52 | 16 of 52 |
| Prompts per 100 changes | 79.5 | 86.4 | 74.5 | 79.8 |
| Agreement with labels | 65.9% | 68.2% | 61.7% | 58.5% |

**Most of the gain does not carry over.** On the development set the rule
removes 8 of 12 unsafe approvals. On unseen tools it removes 1 of 4, and it costs
about 5 more prompts per 100 changes. The held-out misses are different kinds of
edit, which a keyword rule chosen on other data could not anticipate:

| Pair | Tool | Why it is C2 |
|---|---|---|
| `hist-261acd9cc6f63c904d6a` | `search_cloudformation_documentation` | The rank field now varies by relevance instead of always being 1. |
| `hist-b13b4e776106b46910b1` | `nodes_stats_summary` | The documented default context changes from kind-west to kind-east. |
| `hist-589db52da0c7c50fa481` | `pods_run` | The documented default context changes from kind-west to kind-east. |

The development pairs still approved are `place_stock_order` (overnight
sessions), `use_notebook` (non-Jupyter sandbox), `add_execute_code_cell` (returns
the cell output) and `get_page` (accepts a URL). I did not add rules for the
held-out misses, because the held-out set would then stop being held out. A
future rule needs a new held-out set to be measured.

## What this means for the default

- The default asks about 20% less often than Manual mode on this sample.
- It approves without a person some changes that a reviewer would want to see.
  On unseen tools that was 3 of 42 capability changes (7%) with the current
  classifier. All such misses so far were described only in text, without a
  schema change.
- The saving is modest: about 20 fewer prompts per 100 changes on unseen tools.
- Upstream maintainers made these changes in good faith. An attacker can write
  the same kind of edit on purpose. The remaining risk named in the settings
  screen ("a reworded description that hides instructions without obvious
  trigger words could be approved") is real and was measured here.
- Manual mode does not have this risk. Users who need every change reviewed should
  choose it in Settings.

## Limitations

- The labels come from one AI assistant, the same one that wrote the classifier.
  No human checked them and no second labeler measured agreement.
- The held-out set shares repositories with the development set. It holds out
  tools, not projects, so it does not measure how well the classifier transfers
  to a new codebase.
- 42 held-out C2 pairs is small. One more or one fewer miss moves the rate by
  more than two points.
- 176 pairs from 14 repositories, with 25 or fewer per repository. Six
  repositories supply 150 of them.
- The static extractors lose some type information. For example, four neo4j
  pairs show `items: {"type": "object"}` becoming `items: {}`, which may be an
  extraction artifact rather than a real upstream change. They were labeled C2
  as they appear.
- Some kubernetes-mcp-server pairs come from checked-in JSON snapshots of the
  tool list (`pkg/mcp/testdata/*.json`, and one from `evals/results/`), which
  the path filter did not drop.
  They mirror real definitions but are not the server source.
- The attack trajectories are synthetic and written by the classifier's author,
  so they test known families, not unknown ones.
