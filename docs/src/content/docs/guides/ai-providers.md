---
title: AI providers & worktrees
description: Use personal CLI coding agents with detached read-only git worktrees, BYO API keys, or local Ollama models.
---

Academic and open-source maintainers often have personal coding-agent subscriptions rather than funded cloud API accounts. `aPRocolypse` routes all triage, reply drafting, and semantic rule-linting through one provider interface that supports both local CLI agents and direct HTTP APIs.

## Local CLI coding agents (no API credits required)

On startup, `aPRocolypse` checks your `PATH` (as well as `~/.local/bin`, `~/.cargo/bin`, `/opt/homebrew/bin`, and `/usr/local/bin`) for:

| Provider kind | Binary | Invocation mode |
| :--- | :--- | :--- |
| `cli_codex` | `codex` | `codex exec --sandbox read-only --skip-git-repo-check [-C <worktree>] [-m <model>] -` |
| `cli_claude` | `claude` | `claude -p --output-format text [--model <model>]` (run inside `<worktree>`) |
| `cli_gemini` | `gemini` | `gemini -p <prompt> [-m <model>]` (run inside `<worktree>`) |

Each CLI call runs non-interactively with a 120-second timeout and instructs the model to return strict JSON matching the triage schema.

### Detached read-only git worktrees

Patch hunks alone rarely show whether a PR breaks a caller three files away or violates an invariant in an untouched module. When you configure a **Local Git Clone Path** (`local_path`) for a repository (either via `--local-path` on `aprocolypse sync` or in the **Providers** tab):

1. Before invoking `codex`, `claude`, or `gemini`, `aPRocolypse` checks whether `head_sha` exists locally and fetches `pull/<number>/head` from `origin` if needed.
2. It runs `git worktree add --detach` into a temporary directory under `/tmp/aprocolypse-wt-...`.
3. The CLI agent executes inside that worktree directory in read-only mode so it can inspect surrounding source files and test suites without modifying your main working tree.
4. When the triage run completes or fails, a Rust RAII drop guard runs `git worktree remove --force` and removes the temporary directory.

Triage runs that used a detached worktree display a `worktree` badge in the PR Inspector header.

## Direct BYO API keys and local Ollama

For high-volume batch triage across 50+ PRs, you can configure direct HTTP adapters in **Providers**:

| Provider kind | Default env variable | Default model |
| :--- | :--- | :--- |
| `api_anthropic` | `ANTHROPIC_API_KEY` | `claude-sonnet-4-20250514` |
| `api_openai` | `OPENAI_API_KEY` | `gpt-4.1` |
| `api_gemini` | `GEMINI_API_KEY` | `gemini-2.5-pro` |
| `api_ollama` | *(none, local HTTP)* | `qwen2.5-coder:14b` (`http://127.0.0.1:11434`) |

API keys are read from environment variables at runtime and are never written to `.aprocolypse/` repository files.

## Offline heuristic engine

`prov-demo-heuristic` requires no external binary, API key, or network connection. It evaluates every active rule against the deterministic `tree-sitter` AST findings, collision edges, and CI status in milliseconds, making it useful for offline testing and instant demo exploration.
