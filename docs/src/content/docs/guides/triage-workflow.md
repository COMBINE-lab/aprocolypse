---
title: Triage workflow & AST scanner
description: How aPRocalypse classifies PRs, runs tree-sitter AST checks, detects collisions, and surfaces contributor provenance.
---

Every PR passes through three local stages before you take any action on GitHub: deterministic AST scanning, portfolio collision analysis, and AI triage against your repository's compiled rule set.

## The six triage lanes

| Lane | Key | Typical criteria |
| :--- | :--- | :--- |
| Fast-Track Safe | `fast_track_safe` | Small doc/typo fix or isolated bug fix with tests, green CI, zero blockers, and zero file collisions |
| Likely Good — Needs Validation | `likely_good_needs_validation` | Sound change missing edge-case unit tests or a benchmark run |
| Behavioral / Algorithmic | `behavioral_algorithmic_change` | Modifies scientific outputs, default parameters, scoring, or statistical methods |
| Large Feature / Arch | `large_feature` | Broad multi-file addition needing architectural sign-off and resource benchmarks |
| Duplicate / Competing | `duplicate_competing` | Overlaps another open PR targeting the same issue or modifying the same files |
| Policy / Integrity Violation | `policy_violation` | Weakens test tolerances, skips tests, silently shifts defaults, or violates blocking rules |

## Tree-sitter AST scientific scanner

Before calling any LLM, `aPRocalypse` parses each modified source file's added and removed diff lines with [`tree-sitter`](https://tree-sitter.github.io/tree-sitter/). Five languages have built-in AST grammars:

| Language | File extensions | AST badge |
| :--- | :--- | :--- |
| Rust | `.rs` | `AST:RUST` |
| Python | `.py`, `.pyi` | `AST:PYTHON` |
| C | `.c`, `.h` | `AST:C` |
| C++ | `.cpp`, `.cc`, `.cxx`, `.hpp`, `.hh`, `.hxx` | `AST:CPP` |
| R | `.r`, `.R` | `AST:R` |

Parsing concrete syntax trees avoids false positives from comments and prose strings. The scanner checks for:

- **Tolerance relaxation (`TOLERANCE_RELAXED`):** Widening numeric tolerance arguments (`rtol`, `atol`, `abs_tol`, `rel_tol`, `epsilon`, `tolerance`, `tol`) inside assertions (`assert`, `np.allclose`, `pytest.approx`, `assert_relative_eq!`, `EXPECT_*`, `expect_equal`) by more than 1.5x.
- **Deleted assertions and skipped tests (`ASSERTIONS_REMOVED`, `TEST_SKIPPED`):** Net reductions in assertion nodes inside test files, or newly introduced `#[ignore]`, `@pytest.mark.skip`, `@pytest.mark.xfail`, `@unittest.skip`, or R `testthat::skip*` calls.
- **Genomic coordinate arithmetic (`BIO_COORD_UNTESTED`, `BIO_COORD_TOUCHED`):** AST binary or range expressions (`+ 1`, `- 1`, `..=`, `saturating_sub(1)`) on coordinate identifiers (`start`, `end`, `pos`, `offset`, `exon_start`, `bed_start`, `gtf_start`, `ref_pos`, etc.). Flagged as a blocker when no test file is modified in the same PR.
- **Bio-format parser panics (`BIO_PARSER_PANIC_ADDED`):** New `.unwrap()`, `.expect()`, or `panic!()` calls inside FASTQ, FASTA, BAM/SAM, VCF, GTF/GFF, or BED parser paths.
- **Silent default-parameter shifts (`SILENT_DEFAULT_SHIFT`, `DEFAULT_PARAM_CHANGED`):** Modified defaults on scientific parameters (`phred`, `min_qual`, `mapq`, `kmer_size`, `minimizer_w`, `gap_open`, `gap_extend`, `fdr`, `alpha`, `seed`, `max_iter`). Treated as a blocker when the parameter name does not appear in the PR title or body.
- **PR-level heuristics:** Unsubstantiated speedup/memory claims (`UNSUBSTANTIATED_PERF_CLAIM`), large PRs over 300 LOC with no linked issue (`LARGE_PR_NO_ISSUE`), wide file sprawl (`FILE_SPRAWL`), and AI summary boilerplate with no disclosure (`SUSPECTED_UNDISCLOSED_AI`).

## Collision clustering

Across all open PRs in a repository, `aPRocalypse` computes three edge types:

1. `same_issue`: Two PRs reference the same GitHub issue number (`Fixes #142`, `Closes #142`).
2. `duplicate_intent`: Two PRs modify overlapping files and have high lexical similarity in titles and descriptions, even when neither references an issue.
3. `file_collision`: Two PRs touch the same files and risk merge conflicts.

Connected components are grouped into clusters in the **Collisions** view, with a heuristic recommendation identifying the lowest-risk candidate based on CI status, static blockers, diff size, and test additions.

## Contributor provenance signals

During GitHub sync, `aPRocalypse` records lightweight, non-blocking context for each PR author:
- Repository association (`MEMBER`, `COLLABORATOR`, `CONTRIBUTOR`, `FIRST_TIME_CONTRIBUTOR`) and count of prior merged PRs in the repo.
- Whether the author linked a discussed issue before opening the PR.
- Recent 7-day cross-repository PR volume (when available from GitHub search) to flag rapid-fire drive-by submissions softly.

First-time contributors are never blocked automatically. In scientific open source, valuable bug fixes often arrive from graduate students or domain researchers opening their first PR on a project; provenance pills sit alongside the diff and rule evaluations as context only.

## Guardrailed merge and reply drafting

Clicking **Safe Merge** is enabled only when all five pre-flight checks pass:
1. CI status is `passing`.
2. Zero static blockers and zero failing blocker rules.
3. Zero unresolved validation gates.
4. Zero file collisions or competing open PRs.
5. Fresh triage matching the current `head_sha` with category `fast_track_safe` or risk score `<= 25`.

Maintainers can expand the pre-flight checklist and choose **Maintainer Override & Merge Anyway** when appropriate. In the **Reply Drafter** tab, you pick an intent (`request_validation`, `request_changes`, `proof_of_understanding`, `close_duplicate`, or `approve_note`), generate a rule-cited Markdown reply using your selected AI provider, edit the text directly, and post to GitHub only when satisfied.

## PR conversation timeline and unified multi-repo inbox

Each PR Inspector includes a **Discussion** tab showing the opening PR description together with synced issue comments and inline review comments. Click **Refresh Comments** to pull new replies from GitHub without re-syncing the whole repository.

If you maintain several repositories, choose **All Repositories [Inbox]** from the top-left repo switcher. The Triage Queue then aggregates open PRs across every synced repository with repo badges on each card and full search filtering by repository name.

## Keyboard shortcuts

Press `?` anywhere in the dashboard to display the shortcut sheet:

| Key | Action |
| :--- | :--- |
| `j` / `k` or `↓` / `↑` | Select next / previous PR in the filtered queue |
| `/` | Focus the PR search filter |
| `1` | Open Triage & Rules tab |
| `2` or `d` | Open Diff & Flags tab |
| `3` or `c` | Open Discussion timeline tab |
| `4` or `g` | Open Validation Gates tab |
| `5` or `r` | Open Reply Drafter tab |
| `t` | Run Re-Triage / Delta Re-Triage on the selected PR |
| `m` | Run Guardrailed Safe Merge (opens pre-flight checklist if blocked) |
| `?` / `Esc` | Toggle or close the shortcut sheet |
