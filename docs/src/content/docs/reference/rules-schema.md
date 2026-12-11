---
title: Rule pack YAML schema
description: Complete field reference for .aprocolypse/rules.yaml, shareable RulePack files, policy slots, and rules.lock.json.
---

## Repository config (`.aprocolypse/rules.yaml`)

| Field | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `version` | string | No (default `"1"`) | Schema version string. |
| `extends` | list of strings | No | Ordered list of pack references: `builtin:<name>`, `local:<name>`, `github:owner/repo/path.yaml@ref`, or `https://...`. |
| `exclude_paths` | list of globs | No | Repository-wide path exclusions (e.g. `"target/**"`, `"docs/assets/**"`). |
| `disable` | list of rule IDs | No | Canonical rule IDs to disable from inherited packs. |
| `overrides` | map (`rule_id` → object) | No | Partial overrides for inherited rules: `severity`, `enabled`, `policy_value`, `path_globs`, `params`, `note`. |
| `rules` | list of `RuleDefinition` | No | Repository-local custom rules. |

## Shareable `RulePack` file

| Field | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `pack_ref` | string | Yes | Unique pack identifier (e.g. `community:bio-rnaseq-standards`). Overridden by remote ref when fetched from GitHub/URL. |
| `name` | string | Yes | Human-readable pack title. |
| `version` | string | Yes | SemVer pack version string. |
| `description` | string | Yes | Concise summary of what the pack checks. |
| `domain` | string | No | Domain label (e.g. `bioinformatics`, `scientific`, `general`). |
| `rules` | list of `RuleDefinition` | Yes | Rule definitions exported by this pack. |

## `RuleDefinition` fields

| Field | Type | Values / format |
| :--- | :--- | :--- |
| `id` | string | Namespaced canonical ID (`pack/rule-slug`). |
| `title` | string | Short rule title shown in evaluations and reply citations. |
| `description` | string | Concrete requirement evaluated by the scanner and/or AI agent. |
| `severity` | string | `blocker`, `warn`, or `info`. |
| `category` | string | `scientific_integrity`, `bioinformatics`, `testing`, `ai_disclosure`, or `intake`. |
| `check_type` | string | `deterministic`, `llm`, or `hybrid`. |
| `path_globs` | list of strings | File globs where this rule applies (empty = all files). |
| `exclude_paths` | list of strings | Per-rule glob exclusions. |
| `policy_slot` | string (optional) | Typed slot key used by the Layer 2 conflict detector. |
| `policy_value` | string (optional) | Value asserted for `policy_slot`; differing values on overlapping globs trigger an error. |
| `params` | map | Optional structured parameters (e.g. `max_loc: 300`, `max_rss_gb: 4`). |
| `suggested_gate_profile` | string (optional) | Validation profile key suggested when this rule fails. |
| `enabled` | boolean | Default `true`. |

## Standard `policy_slot` keys

| Policy slot | Values used in built-in packs |
| :--- | :--- |
| `tests.tolerance_relaxation` | `forbid_unjustified` |
| `numerics.rng_determinism` | `explicit_seed` |
| `ai.disclosure` | `required` |
| `ai.pr_descriptions` | `human_concise`, `forbid` |
| `intake.issue_first_min_loc` | Numeric string (`"300"`, `"100"`) |
| `bio.coordinate_convention` | `explicit_format_checked` |
| `validation.algorithmic_change` | `reference_dataset_required` |
| `bio.default_param_stability` | `explicit_migration_note` |
| `bio.memory_budget` | `streaming_preferred` |

## Lockfile (`.aprocolypse/rules.lock.json`)

| Field | Description |
| :--- | :--- |
| `schema_version` | Lockfile format version (`"1"`). |
| `generated_at` | UTC RFC 3339 timestamp of compilation. |
| `ruleset_hash` | Full SHA-256 hex digest of the compiled effective ruleset. |
| `packs[].pack_ref` | Pack reference string from `extends:`. |
| `packs[].source_kind` | `builtin`, `github`, `url`, or `local`. |
| `packs[].resolved_commit` | Exact Git commit SHA for `github:` packs (`null` for built-in/local packs). |
| `packs[].sha256` | Full SHA-256 hex digest of the pack YAML content. |
