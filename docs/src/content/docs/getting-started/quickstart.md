---
title: Quickstart & demo sandbox
description: Walk through triage lanes, collision clusters, validation hooks, and live GitHub sync.
---

On first launch, `aPRocolypse` seeds a synthetic bioinformatics repository (`bioflow-rs/kmerkit`) with 15 open PRs in your local SQLite database. Actions in Demo Mode (safe merge, posting drafted comments, syncing GitHub status checks, running validation hooks) are simulated locally and never call GitHub.

## 1. Explore the triage queue

Start the server and open `http://127.0.0.1:8787`.

<img src="/aprocolypse/screenshot-triage-queue.png" alt="Triage Queue and PR Inspector" class="apro-shot" />

The left sidebar filters open PRs by triage lane (`Fast-Track`, `Needs Validation`, `Algorithmic`, `Large Feature`, `Competing`, `Policy Violation`) plus three operational slices:
- **Merge-Ready Safe:** PRs that pass all five pre-flight merge guardrails.
- **Needs Delta Re-Triage:** PRs where the author pushed a newer `head_sha` since the previous triage run.
- **Has Collisions:** PRs linked to at least one other open PR by issue number, overlapping files, or similar intent.

Try inspecting three contrasting demo PRs:
1. **PR #205 (`fix(quant): stabilize multi-mapping EM convergence test`):** Open **Diff & Flags** to inspect the `AST:PYTHON` blocker flags where `rtol` was widened from `1e-6` to `1e-2`, assertions were deleted, and `@pytest.mark.skip` was added. Look at the **Contributor Context** strip to see soft provenance signals alongside the code findings.
2. **PR #211 (`perf(bam): parallel BGZF decompression`):** Notice the **New Commit Pushed Since Last Triage** banner. Click **Run Delta Re-Triage** to evaluate the latest commit against the two already-passed validation gates and the one remaining peak-RSS gate.
3. **PR #204 (`perf(index): switch to syncmer-based minimizer subsampling`):** Open the **Validation Gates** tab and click **Run Hook** on both attached gates to see parsed runtime, peak RSS, and Spearman concordance metrics populate on the gate cards.

## 2. Inspect competing PRs in the Collision Map

Switch to **Collisions** in the top bar.

<img src="/aprocolypse/screenshot-collision-map.png" alt="PR Collision Map" class="apro-shot" />

In the demo repository, three open PRs (`#203`, `#209`, and `#210`) target Issue `#142` (reverse-strand GTF-to-BED coordinate conversion), and two PRs (`#212` and `#214`) touch `src/stats/fdr.rs` without citing the same issue. Select either cluster to compare diff size, CI status, static blockers, and AI summaries side by side.

## 3. Test live rule-pack conflict detection

Switch to **Rules & Packs**. Click **Add to Repo** on `builtin:strict-ai-intake`. Because `builtin:core-scientific` and `builtin:strict-ai-intake` assign incompatible values to the `ai.pr_descriptions` and `intake.issue_first_min_loc` policy slots, the compiler displays a conflict banner with one-click buttons to keep either rule.

## 4. Connect a real GitHub repository

Switch to **Providers** and enter any `owner/repo` (for example, `COMBINE-lab/salmon` or `COMBINE-lab/oarfish`) under **Connect & Sync a Live GitHub Repo**. If you have a local clone on disk, enter its path in the optional local clone box so CLI coding agents can run inside read-only detached git worktrees.

You can also sync from the command line:

```bash
./backend/target/release/aprocolypse sync COMBINE-lab/oarfish \
  --max-prs 30 \
  --local-path /path/to/local/oarfish
```

To restore the demo repository to its original state after testing simulated merges or edits, click **Reset Demo Sandbox** in **Providers**.
