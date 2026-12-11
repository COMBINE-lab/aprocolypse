---
title: Composable rule packs
description: How to compose, share, lock, and conflict-check repository PR triage rules.
---

Prose `CONTRIBUTING.md` files are still synced into agent context automatically, but prose alone is hard to enforce consistently across dozens of open PRs. `aPRocolypse` stores machine-readable triage policies in `.aprocolypse/rules.yaml`, built by composing reusable **rule packs**.

<img src="/aprocolypse/screenshot-rules-studio.png" alt="Composable Rule Packs Studio" class="apro-shot" />

## Basic `.aprocolypse/rules.yaml`

A repository config declares an ordered list of packs in `extends:`, optional global `exclude_paths:`, per-rule `overrides:` or `disable:` entries, and any repo-local `rules:`.

```yaml
version: "1"

extends:
  - builtin:core-scientific
  - builtin:bioinformatics
  - github:COMBINE-lab/aprocolypse/examples/rnaseq-community-pack.yaml@main

exclude_paths:
  - "target/**"
  - "docs/assets/**"

disable:
  - sci/concise-human-description

overrides:
  bio/peak-memory-streaming:
    severity: blocker
    params:
      max_rss_gb: 8
```

Every rule uses a namespaced canonical ID (`<pack>/<rule-name>`, such as `bio/coordinate-bounds` or `sci/tolerance-integrity`) so independently authored packs do not collide on generic numbering like `R-01`.

## Built-in packs

| Pack reference | Domain | Rules included |
| :--- | :--- | :--- |
| `builtin:core-scientific` | Scientific OSS | `sci/tolerance-integrity`, `sci/reproducibility-rng`, `sci/claim-vs-diff`, `sci/ai-disclosure`, `sci/concise-human-description`, `sci/issue-first-large-pr` |
| `builtin:bioinformatics` | Bioinformatics & genomics | `bio/coordinate-bounds`, `bio/strand-revcomp-invariants`, `bio/malformed-empty-inputs`, `bio/reference-dataset-validation`, `bio/phred-and-stat-defaults`, `bio/peak-memory-streaming` |
| `builtin:strict-ai-intake` | High-friction AI policy | `strict-ai/forbid-ai-pr-body`, `strict-ai/issue-first-100loc` |

## Writing and sharing a custom pack

Labs or consortia can publish standalone YAML packs in any GitHub repository and share them across tools. Each pack file declares `pack_ref`, metadata, and a `rules:` array:

```yaml
pack_ref: community:bio-rnaseq-standards
name: RNA-seq & Single-Cell Quantification Pack
version: "1.0.0"
description: Policy pack for transcriptomics pipelines.
domain: bioinformatics
rules:
  - id: rnaseq/library-strandedness
    title: Verify Stranded & Unstranded Library Types (ISR / ISF / IU)
    description: Edits to read orientation or fragment scoring must test ISR, ISF, and IU libraries.
    severity: blocker
    category: bioinformatics
    check_type: llm
    path_globs: ["src/quant/**", "src/align/**"]
    policy_slot: bio.rnaseq_strandedness
    policy_value: explicit_test_required
    suggested_gate_profile: bio-ref-cohort
    enabled: true
```

## Remote pack resolution and `.aprocolypse/rules.lock.json`

To use a remote pack, reference it in `extends:` using either:
- `github:owner/repo/path/to/pack.yaml@ref` (branch, tag, or commit SHA)
- A raw HTTPS URL (`https://...`)

In **Rules & Packs → Import / Remote Pack**, paste the reference and click **Fetch & Pin Pack** (or call `POST /api/repos/{id}/rules/sync-remote`). `aPRocolypse` queries GitHub for the exact commit SHA behind `@ref`, downloads the YAML pinned to that commit, computes its SHA-256 digest, caches it in SQLite, and generates a deterministic `.aprocolypse/rules.lock.json`:

```json
{
  "schema_version": "1",
  "generated_at": "2026-12-11T16:00:00Z",
  "ruleset_hash": "9c2e8a41...",
  "packs": [
    {
      "pack_ref": "github:COMBINE-lab/aprocolypse/examples/rnaseq-community-pack.yaml@main",
      "source_kind": "github",
      "version": "1.0.0",
      "resolved_commit": "ef53830...",
      "source_url": "https://github.com/COMBINE-lab/aprocolypse/blob/ef53830.../examples/rnaseq-community-pack.yaml",
      "sha256": "4b91d...",
      "rule_count": 2
    }
  ]
}
```

Committing both `.aprocolypse/rules.yaml` and `.aprocolypse/rules.lock.json` ensures upstream edits to a shared pack cannot silently alter a repository's policy.

## Three-layer conflict detection

Whenever you edit `.aprocolypse/rules.yaml` or compose multiple packs, the rule compiler runs three layers of conflict analysis:

### Layer 1: Structural conflicts (deterministic)
- **Unknown pack reference:** A pack listed in `extends:` is neither built-in nor imported/synced.
- **Duplicate rule IDs:** Two sibling packs define the same rule ID without an explicit repo-level `overrides:` entry.
- **Disable/override contradiction:** A rule appears in `disable:` while `overrides.<id>.enabled` is `true`.
- **Shadowed path globs:** Every `path_globs` pattern on an active rule is masked by repository `exclude_paths:`.

### Layer 2: Typed `policy_slot` contradictions (deterministic)
Rules may declare a `policy_slot` and `policy_value` from a shared policy vocabulary (for example, `ai.pr_descriptions`, `tests.tolerance_relaxation`, `bio.coordinate_convention`, or `intake.issue_first_min_loc`). If two active rules assign different values to the same `policy_slot` on overlapping `path_globs`, the compiler raises a deterministic conflict error.

For example, composing `builtin:core-scientific` (`ai.pr_descriptions = human_concise`, `intake.issue_first_min_loc = 300`) with `builtin:strict-ai-intake` (`ai.pr_descriptions = forbid`, `intake.issue_first_min_loc = 100`) immediately flags both slots. In the Rules Studio, each conflict card includes one-click **Keep Rule A** / **Keep Rule B** buttons that add the losing rule to `disable:` and recompile.

### Layer 3: Semantic rule-linter (AI pass)
Because custom rules contain free-text LLM instructions, click **AI Semantic Rule-Lint (Layer 3)** in Rules Studio to ask your configured provider to inspect active overlapping rules for subtle prose contradictions (such as requiring large benchmark fixtures on every change while enforcing a strict 100-LOC cap).
