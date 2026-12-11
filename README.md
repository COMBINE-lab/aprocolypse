<p align="center">
  <img src="docs/assets/logo-banner.png" alt="aPRocolypse" width="760" />
</p>

<p align="center">
  Local-first pull request triage for maintainers of open-source scientific software.
</p>

---

## Why we built this

Coding agents have lowered the cost of opening a pull request to almost zero. Human review time did not change. Across open-source projects, and especially in scientific software maintained by small academic labs, several drive-by PRs now arrive in the same week for a single open issue. Many compile and pass basic style checks despite introducing subtle numerical regressions, loosened `rtol`/`atol` assertions, undocumented changes to default parameters, or 400-line rewrites for a 10-line bug.

Most existing review bots run inside GitHub as hosted apps that comment on one PR at a time. Maintainers run into two problems with that setup. First, you rarely want an automated bot arguing with a contributor's agent in public threads before you have looked at the queue. Second, per-PR comments provide no view of the backlog as a whole: which three PRs modify the same function for the same issue, which trivial fixes can be merged right away, and which algorithmic changes still lack benchmark numbers on a reference dataset.

`aPRocolypse` is a local web server written in Rust (`axum` + SQLite) with a React/TypeScript interface compiled into the binary. You run it on your own machine against your own GitHub credentials (`gh auth token` or a PAT) and your own AI accounts. All triage, diff scanning, collision clustering, and reply drafting stay local until you click Post or Merge.

The core workflow applies to any GitHub repository, with built-in rule packs and validation templates tuned from day one for bioinformatics and genomics tools (Rust, Python, C/C++).

---

## What v0.1 does

### Portfolio view and PR collision graph
When you sync a repository, `aPRocolypse` computes pairwise links across open PRs for shared issue references (`same_issue`), overlapping modified files (`file_collision`), and high lexical/file overlap (`duplicate_intent`). The Collision Map renders connected clusters and opens a side-by-side comparison of competing PRs so you can inspect diff size, CI status, and static flags in one view before picking a winner.

### Zero-token scientific diff scanner
Before invoking any LLM, a deterministic Rust scanner inspects every synced diff and records concrete findings:
- Relaxed numerical tolerances (`rtol`, `atol`, `epsilon`), net reductions in test assertions, or newly added `skip`/`xfail`/`#[ignore]` markers.
- Edits to genomic coordinate arithmetic (`start`/`end`/`pos` offsets in BED, GTF/GFF, VCF, SAM/BAM code) submitted without corresponding boundary tests.
- Unmentioned changes to default parameters (Phred offsets, `min_qual`, `mapq`, `kmer_size`, `minimizer_w`, `seed`, FDR/alpha cutoffs).
- Quantitative speedup or memory claims in PR descriptions with no accompanying benchmark numbers, wide multi-file diffs (>300 LOC) with no linked issue, and verbose boilerplate without AI tool disclosure.

### Composable rule packs with conflict detection
Repository policies live in `.aprocolypse/rules.yaml` alongside `CONTRIBUTING.md`. You compose ordered packs via `extends:` and adjust individual rules with `overrides:` or `disable:`. Three packs ship built in (`builtin:core-scientific`, `builtin:bioinformatics`, and `builtin:strict-ai-intake`), and you can import or export portable YAML packs to share across labs (see `examples/bioinformatics-rules.yaml` and `examples/rnaseq-community-pack.yaml`).

When two packs are composed, the rule compiler runs three conflict checks:
1. Structural checks for duplicate rule IDs across sibling packs, contradictory `disable`/`override` entries, and shadowed `path_globs`.
2. Policy-slot checks: you can assign a typed `policy_slot` and `policy_value` to a rule (such as `ai.pr_descriptions` or `intake.issue_first_min_loc`), and the compiler flags incompatible values on overlapping globs with one-click resolution in the Rules Studio.
3. An optional AI semantic lint pass that inspects overlapping natural-language rules for contradictory wording.

### Validation gates tied to reference datasets
Unit tests alone rarely show whether a new minimizer heuristic, EM solver change, or VCF parser edit is safe to merge. In the PR Inspector, you can attach structured validation gates (from reusable profiles such as GRCh38 chr22 RNA-seq cohort concordance, 0/1-based coordinate edge cases, and 10M-read peak RSS budgets, or as custom entries) specifying a Zenodo DOI, SRA/ENA accession, URL, checksum, and numeric acceptance criteria. You can export the attached gates as a Markdown checklist with an embedded YAML block so contributors and their agents have exact acceptance criteria before requesting re-review.

For each triage run, `aPRocolypse` records the PR's `head_sha`. When a contributor pushes follow-up commits, the server marks the PR for delta re-triage and compares the new state against previously failing rules and open validation gates.

### Local CLI agents and BYO API keys
Many academic maintainers have personal coding-agent subscriptions rather than paid API credits. `aPRocolypse` detects local `codex`, `claude`, and `gemini` CLIs on your `PATH` and runs them in non-interactive, read-only mode. You can also configure direct Anthropic, OpenAI, Google Gemini, or local Ollama endpoints, or test the workflow immediately with the built-in offline heuristic engine.

### Guardrailed actions
For fast-track PRs, the inspector displays a 5-check pre-flight bar (passing CI, zero static/rule blockers, zero open validation gates, zero file collisions, fresh low-risk triage). Clicking Merge triggers a GitHub squash merge (or a local simulation in Demo Mode).

The Reply Drafter generates editable Markdown replies grounded in failed rule IDs, attached dataset gates, and optional technical "proof-of-understanding" questions for complex submissions. Nothing is posted to GitHub until you review the text and click Post.

---

## Screenshots

<p align="center">
  <img src="docs/assets/screenshot-triage-queue.png" alt="Triage Queue and PR Inspector" width="880" />
</p>

<p align="center">
  <img src="docs/assets/screenshot-collision-map.png" alt="PR Collision Map and Side-by-Side Comparator" width="880" />
</p>

<p align="center">
  <img src="docs/assets/screenshot-rules-studio.png" alt="Composable Rule Packs and Conflict Detector" width="880" />
</p>

---

## Quick start

`aPRocolypse` ships with a built-in bioinformatics demo repository (`bioflow-rs/kmerkit`, 15 synthetic PRs) so you can try every workflow locally without touching a live GitHub repo.

### Prerequisites
- Rust toolchain (`rustc` / `cargo`, edition 2024)
- Node.js 20+ (only required to build the frontend bundle)
- Optional: GitHub CLI (`gh auth login`) or `GITHUB_TOKEN`, plus any local CLI agent (`codex`, `claude`, `gemini`)

### Build and run as a single binary
```bash
# 1. Build the React/TypeScript frontend
cd frontend
npm install
npm run build

# 2. Build the Rust server with the UI embedded
cd ../backend
cargo build --release --features embed-ui

# 3. Start the local dashboard
./target/release/aprocolypse serve --port 8787
```

Open `http://127.0.0.1:8787`.

### Development mode (hot-reloading UI)
```bash
# Terminal 1: Rust API server on :8787
cd backend && cargo run -- serve --port 8787

# Terminal 2: Vite dev server on :5173 (proxied to :8787)
cd frontend && npm install && npm run dev
```

### Sync a live GitHub repository
You can sync from **Providers** in the UI or from the command line:
```bash
./backend/target/release/aprocolypse sync owner/repo --max-prs 30
```

---

## Roadmap

### Near term (v0.2)
- Replace regex heuristics in the static scanner with `tree-sitter` AST queries for Rust, Python, C/C++, and R so coordinate arithmetic, default arguments, and assertion removals are detected with fewer false positives.
- Check out a PR head into a temporary read-only git worktree so `codex`, `claude`, or `gemini` CLIs can inspect surrounding call sites and test suites instead of only the patch text.
- Resolve remote rule packs (`github:owner/repo/pack@tag`) directly and pin commit SHAs and SHA-256 digests in `.aprocolypse/rules.lock.json`.
- Mirror validation gate checklists to a GitHub PR status check or structured labels when a maintainer approves it.

### Medium term (v0.3+)
- Bind a validation gate to a local command, Snakemake/Nextflow test profile, or GitHub Actions workflow dispatch and ingest benchmark metrics (runtime, peak RSS, Spearman correlation, F1) directly into the gate card.
- Surface lightweight contributor provenance signals (prior merged PRs in the repo, linked issue discussion history, cross-repo spray-gun patterns) without blocking first-time academic contributors.
- Add a background batch-triage worker pool with configurable concurrency limits, per-provider rate budgets, and automatic routing (for example, local Ollama for initial bucketing and `codex`/`claude` CLI for high-risk algorithmic PRs).
- Add an optional Postgres backend and GitHub App OAuth so a lab or consortium can share triage state, validation sign-offs, and custom rule packs across co-maintainers.

---

## License

BSD 3-Clause License. See [LICENSE](LICENSE).
