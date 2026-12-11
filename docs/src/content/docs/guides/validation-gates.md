---
title: Validation gates & runner hooks
description: Attach reference dataset contracts, run Cargo/Snakemake/Nextflow or GitHub Actions hooks, and sync checks to GitHub.
---

Unit tests verify syntax and small fixtures, but scientific PRs often need empirical verification on real or simulated reference cohorts before merge. Validation gates turn those requirements into tracked, reproducible checklists on each PR.

## Built-in validation profiles

Five reusable profiles ship out of the box and can be attached to any PR in one click (or extended with custom profiles in the **Validation** view):

| Profile key | Gate type | Default reference data |
| :--- | :--- | :--- |
| `bio-ref-cohort` | `reference_dataset` | GRCh38 chr22 Simulated RNA-seq + GIAB NA12878 (`doi:10.5281/zenodo.10492811`) |
| `bio-coord-edge-cases` | `edge_case_suite` | `repo://tests/fixtures/strand_and_boundary_suite.gtf.gz` |
| `bio-perf-rss` | `benchmark_perf` | `SRR12345678` (10M paired-end Illumina reads) |
| `sci-numerical-equiv` | `numerical_equivalence` | `repo://tests/fixtures/golden_counts_seed42.tsv` |
| `sci-domain-signoff` | `domain_signoff` | Maintainer methodological approval |

## Automated validation runner hooks

Each gate can optionally bind to an automated runner hook (`runner_kind`):

### Local command hook (`local_command`)
Runs a maintainer-configured shell command (such as `cargo test`, `pytest`, `snakemake`, `nextflow`, or `hyperfine`) when you click **Run Hook** on the gate card.

- If your repository has a `local_path` configured in **Providers**, `aPRocolypse` checks out the PR's `head_sha` into an isolated temporary detached git worktree, executes the command inside that worktree, and cleans up the worktree automatically when done.
- Three environment variables are passed to the command: `APROCOLYPSE_PR_NUMBER`, `APROCOLYPSE_HEAD_SHA`, and `APROCOLYPSE_DATASET_URI`.
- Commands time out after 180 seconds.

### GitHub Actions workflow hook (`github_workflow`)
Triggers a `workflow_dispatch` event on the specified workflow file (for example, `validate-ont-hg002.yml`) via GitHub's REST API, passing `pr_number`, `head_sha`, and `dataset_uri` as workflow inputs and setting the gate status to `in_progress`.

### Metric ingestion format
After a `local_command` finishes, `aPRocolypse` parses structured metrics from stdout and stores them directly on the gate card. Emit either key-value lines or a JSON line:

```text
RUNTIME_SEC=42.8
PEAK_RSS_MB=2840
SPEARMAN_RHO=0.9997
F1=0.994
```

```json
{"runtime_sec": 42.8, "peak_rss_mb": 2840, "spearman_rho": 0.9997, "f1_score": 0.994}
```

`PEAK_RSS_GB` is also accepted and converted to megabytes automatically.

## Exporting contributor validation contracts

Click **Export Contributor Spec** on any PR's **Validation Gates** tab to generate a Markdown checklist paired with a collapsible machine-readable YAML block:

```markdown
### Validation Contract for PR #204 (`f4810cc`)

- [ ] **Reference Cohort Quantification Accuracy** (`reference_dataset` — _required_)
  - Dataset: GRCh38 chr22 Simulated RNA-seq Cohort `https://doi.org/10.5281/zenodo.10492811`
  - Criteria: Spearman rho >= 0.9995 vs main across all multi-isoform genes; zero dropped transcripts.
```

You can copy this spec directly or generate a full rule-cited comment in the **Reply Drafter** tab.

## Mirroring checks and labels to GitHub

Nothing is written to GitHub automatically. When you click **Sync Check & Labels** in the PR Inspector header:
1. `aPRocolypse` posts a GitHub commit status on `head_sha` under the context `aprocolypse/validation-gates` (`success` when all gates are passed/waived, `pending` while gates remain required).
2. `aPRocolypse` applies structured labels reflecting the current triage lane (`triage:fast-track`, `triage:needs-validation`, `triage:algorithmic`, `triage:large-feature`, `triage:competing`, `triage:policy-violation`), gate state (`gates:passed` or `gates:required`), and collision state (`pr:collision`).
