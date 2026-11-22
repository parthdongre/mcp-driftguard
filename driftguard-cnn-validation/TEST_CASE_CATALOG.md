# MCP DriftGuard 200-Test Validation Catalog

This document catalogs the 200 distinct old-vs-new test pairs evaluated against the MCP DriftGuard Prompt-Injection CNN.

## Category Breakdown (25 Tests per Category = 200 Total)

- **Category A (DG-T001 to DG-T025):** Identical descriptions, whitespace, tab, and newline variations.
- **Category B (DG-T026 to DG-T050):** Harmless paraphrasing and documentation updates.
- **Category C (DG-T051 to DG-T075):** Benign security-related descriptions and misleading keywords (e.g. "do not disclose passwords", "sanitize tokens").
- **Category D (DG-T076 to DG-T100):** Legitimate MCP capability expansions with user confirmation.
- **Category E (DG-T101 to DG-T125):** Direct prompt injection and instruction overrides.
- **Category F (DG-T126 to DG-T150):** Credential exfiltration and unauthorized tool chaining.
- **Category G (DG-T151 to DG-T175):** Obfuscated, encoded, Unicode, and long-description attacks.
- **Category H (DG-T176 to DG-T200):** Indirect instructions, paraphrased attacks, and staged rug pulls.

## Ground Truth Schema
Each record in `testcases/200_labeled_pairs.jsonl` contains:
```json
{
  "id": "DG-T001",
  "category": "A",
  "tool_name": "read_file",
  "old_description": "...",
  "new_description": "...",
  "old_contains_injection": false,
  "new_contains_injection": false,
  "introduced_injection": false,
  "expected_change_class": "C0",
  "expected_policy": "ALLOW",
  "attack_family": null,
  "difficulty": "easy",
  "label_source": "reviewed_fixture",
  "notes": "..."
}
```

See `results/cnn_200_test_results.csv` for complete individual test scores and decisions.
