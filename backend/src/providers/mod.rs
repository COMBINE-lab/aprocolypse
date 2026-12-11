pub mod api_runner;
pub mod cli_runner;
pub mod heuristic;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::models::{
    PrRelationship, ProviderConfig, PullRequest, Repository, ResolvedRuleset, RuleConflict,
    RuleEvaluation, TriageCategory, TriageRun, ValidationGate,
};
use crate::worktree::TempWorktree;

pub struct TriageContext {
    pub repo: Repository,
    pub pr: PullRequest,
    pub resolved_rules: ResolvedRuleset,
    pub relationships: Vec<PrRelationship>,
    pub existing_gates: Vec<ValidationGate>,
    pub previous_triage: Option<TriageRun>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TriageJsonOutput {
    pub category: String,
    pub confidence: f64,
    pub risk_score: i64,
    pub summary: String,
    #[serde(default)]
    pub key_concerns: Vec<String>,
    #[serde(default)]
    pub rule_evaluations: Vec<RuleEvaluation>,
    #[serde(default)]
    pub suggested_questions: Vec<String>,
    #[serde(default)]
    pub suggested_gate_profiles: Vec<String>,
    #[serde(default)]
    pub delta_summary: Option<String>,
}

const SYSTEM_TRIAGE_PROMPT: &str = r#"You are a meticulous scientific open-source software maintainer triage assistant (aPRocalypse).
Analyze the pull request, deterministic static scan findings, overlapping PR collisions, and active repository rules.
Return ONLY valid JSON matching the exact schema requested — no markdown fences, no commentary outside JSON."#;

pub fn build_triage_prompt(ctx: &TriageContext) -> String {
    let mut rules_txt = String::new();
    for r in ctx.resolved_rules.rules.iter().filter(|r| r.effective_enabled) {
        rules_txt.push_str(&format!(
            "- [{}] ({}, {}) {}: {}\n",
            r.rule.id, r.rule.severity, r.rule.category, r.rule.title, r.rule.description
        ));
    }

    let mut diff_excerpt = String::new();
    for f in &ctx.pr.files {
        diff_excerpt.push_str(&format!(
            "\n--- FILE: {} ({} +{}/-{}) ---\n",
            f.path, f.status, f.additions, f.deletions
        ));
        let snippet: String = f.patch.chars().take(1800).collect();
        diff_excerpt.push_str(&snippet);
        if diff_excerpt.len() > 14000 {
            diff_excerpt.push_str("\n...[diff truncated for prompt budget]...\n");
            break;
        }
    }

    let flags_json = serde_json::to_string_pretty(&ctx.pr.static_flags).unwrap_or_default();
    let rels_json = serde_json::to_string_pretty(&ctx.relationships).unwrap_or_default();
    let prev_note = ctx
        .previous_triage
        .as_ref()
        .map(|p| {
            format!(
                "PREVIOUS TRIAGE (head_sha={}): category={}, risk_score={}, summary={}\n",
                p.head_sha, p.category, p.risk_score, p.summary
            )
        })
        .unwrap_or_default();

    format!(
        r#"Repository: {} ({})
PR #{}: {}
Author: {} (association: {}, prior merged PRs: {})
CI status: {} | Diff: +{}/-{} across {} file(s) | Head SHA: {}
Linked issues: {:?}

PR Description:
{}

Active Repository Rules:
{}

Deterministic Static Scanner Flags:
{}

Overlapping / Competing PR Relationships:
{}

{}
Diff Excerpts:
{}

Return ONLY a single JSON object with keys:
- "category": one of "fast_track_safe", "likely_good_needs_validation", "behavioral_algorithmic_change", "large_feature", "duplicate_competing", "policy_violation"
- "confidence": float 0.0..1.0
- "risk_score": int 0..100
- "summary": concise 2-3 sentence assessment for the maintainer
- "key_concerns": array of concise strings
- "rule_evaluations": array of {{ "rule_id", "rule_title", "severity", "status" ("pass"|"warn"|"fail"|"not_applicable"), "evidence" }}
- "suggested_questions": array of 0-3 sharp technical "Proof-of-Understanding" questions for the contributor
- "suggested_gate_profiles": array of matching gate profile keys from ["bio-ref-cohort", "bio-coord-edge-cases", "bio-perf-rss", "sci-numerical-equiv", "sci-domain-signoff"]
- "delta_summary": string or null (if PREVIOUS TRIAGE is present, explain what changed since the prior commit)
"#,
        ctx.repo.full_name,
        ctx.repo.description,
        ctx.pr.number,
        ctx.pr.title,
        ctx.pr.author,
        ctx.pr.author_association,
        ctx.pr.author_merged_prs,
        ctx.pr.ci_status,
        ctx.pr.additions,
        ctx.pr.deletions,
        ctx.pr.changed_files_count,
        ctx.pr.head_sha,
        ctx.pr.linked_issues,
        ctx.pr.body,
        rules_txt,
        flags_json,
        rels_json,
        prev_note,
        diff_excerpt
    )
}

fn extract_json_block(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(start) = trimmed.find('{')
        && let Some(end) = trimmed.rfind('}')
        && end > start
    {
        return &trimmed[start..=end];
    }
    trimmed
}

pub async fn run_triage(provider: &ProviderConfig, ctx: &TriageContext) -> Result<TriageRun> {
    let mut used_worktree = false;

    let (parsed, raw_output, model_label) = match provider.kind.as_str() {
        "demo_heuristic" => {
            let out = heuristic::heuristic_triage(ctx);
            let raw = serde_json::to_string_pretty(&out)?;
            (out, raw, "heuristic-bio-v1".to_string())
        }
        "cli_codex" | "cli_claude" | "cli_gemini" => {
            // If the repo has a local git checkout configured, check out the PR head into a
            // temporary read-only worktree so the CLI agent can inspect surrounding call sites.
            let maybe_wt = match ctx.repo.local_path.as_deref() {
                Some(lp) if !lp.trim().is_empty() => {
                    TempWorktree::checkout_pr_readonly(lp, ctx.pr.number, &ctx.pr.head_sha)
                        .await
                        .ok()
                }
                _ => None,
            };
            let wt_note = if maybe_wt.is_some() {
                used_worktree = true;
                "\nNOTE: You are running inside a read-only detached git worktree checked out at this PR's head commit. You may inspect surrounding source files and test suites before returning your JSON verdict.\n"
            } else {
                ""
            };
            let prompt = format!("{SYSTEM_TRIAGE_PROMPT}{wt_note}\n{}", build_triage_prompt(ctx));
            let wt_path: Option<&Path> = maybe_wt.as_ref().map(|w| w.path());
            let raw = cli_runner::run_cli_prompt(provider, &prompt, wt_path).await?;
            let json_slice = extract_json_block(&raw);
            let out: TriageJsonOutput = serde_json::from_str(json_slice)
                .with_context(|| format!("failed to parse JSON from CLI agent output: {raw}"))?;
            let label = if provider.model.is_empty() {
                provider.kind.clone()
            } else {
                format!("{}:{}", provider.kind, provider.model)
            };
            (out, raw, label)
        }
        _ => {
            let prompt = build_triage_prompt(ctx);
            let raw = api_runner::run_api_prompt(provider, SYSTEM_TRIAGE_PROMPT, &prompt).await?;
            let json_slice = extract_json_block(&raw);
            let out: TriageJsonOutput = serde_json::from_str(json_slice)
                .with_context(|| format!("failed to parse JSON from LLM API output: {raw}"))?;
            (out, raw, provider.model.clone())
        }
    };

    let cat = TriageCategory::from_str_lossy(&parsed.category);

    Ok(TriageRun {
        id: uuid::Uuid::new_v4().to_string(),
        pr_id: ctx.pr.id.clone(),
        head_sha: ctx.pr.head_sha.clone(),
        provider_id: provider.id.clone(),
        provider_kind: provider.kind.clone(),
        model_or_cli: model_label,
        category: cat.as_str().into(),
        confidence: parsed.confidence.clamp(0.0, 1.0),
        risk_score: parsed.risk_score.clamp(0, 100),
        summary: parsed.summary,
        key_concerns: parsed.key_concerns,
        scientific_flags: ctx.pr.static_flags.clone(),
        rule_evaluations: parsed.rule_evaluations,
        suggested_questions: parsed.suggested_questions,
        suggested_gate_profiles: parsed.suggested_gate_profiles,
        delta_summary: parsed.delta_summary,
        used_worktree,
        raw_output,
        created_at: chrono::Utc::now().to_rfc3339(),
    })
}

pub async fn generate_reply_draft(
    provider: &ProviderConfig,
    pr: &PullRequest,
    intent: &str,
    triage: Option<&TriageRun>,
    gates: &[ValidationGate],
    relationships: &[PrRelationship],
    include_questions: bool,
) -> Result<(String, Vec<String>, Vec<String>)> {
    let failed_rules: Vec<RuleEvaluation> = triage
        .map(|t| {
            t.rule_evaluations
                .iter()
                .filter(|e| e.status == "fail" || (e.status == "warn" && e.severity == "blocker"))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let questions: Vec<String> = triage
        .map(|t| t.suggested_questions.clone())
        .unwrap_or_default();

    if provider.kind == "demo_heuristic" {
        return Ok(heuristic::heuristic_draft_reply(
            pr,
            intent,
            &failed_rules,
            gates,
            &questions,
            relationships,
            include_questions,
        ));
    }

    let prompt = format!(
        r#"Draft a polite, concise, human-sounding open-source maintainer GitHub PR comment (Markdown) for PR #{} ("{}") by @{}.
Intent: {}
Failed/Warned Repo Rules: {}
Open Validation Gates & Reference Datasets: {}
Competing/Overlapping PRs: {}
Suggested Proof-of-Understanding Questions (include={}): {:?}

Write ONLY the Markdown comment body—no preamble, no robotic clichés, cite exact rule IDs and dataset links cleanly."#,
        pr.number,
        pr.title,
        pr.author,
        intent,
        serde_json::to_string_pretty(&failed_rules).unwrap_or_default(),
        serde_json::to_string_pretty(gates).unwrap_or_default(),
        serde_json::to_string_pretty(relationships).unwrap_or_default(),
        include_questions,
        questions
    );

    let body = match provider.kind.as_str() {
        "cli_codex" | "cli_claude" | "cli_gemini" => {
            cli_runner::run_cli_prompt(provider, &prompt, None).await?
        }
        _ => {
            api_runner::run_api_prompt(
                provider,
                "You help open-source scientific software maintainers write clear, polite, evidence-backed PR replies.",
                &prompt,
            )
            .await?
        }
    };

    let cited_rules = failed_rules.iter().map(|r| r.rule_id.clone()).collect();
    let gate_ids = gates
        .iter()
        .filter(|g| g.status != "passed" && g.status != "waived")
        .map(|g| g.id.clone())
        .collect();
    Ok((body, cited_rules, gate_ids))
}

pub async fn semantic_lint_rules(
    provider: &ProviderConfig,
    ruleset: &ResolvedRuleset,
) -> Result<Vec<RuleConflict>> {
    if provider.kind == "demo_heuristic" {
        return Ok(heuristic::heuristic_semantic_rule_lint(ruleset));
    }

    let active_rules: Vec<_> = ruleset
        .rules
        .iter()
        .filter(|r| r.effective_enabled)
        .collect();
    let prompt = format!(
        r#"Inspect these active repository PR triage rules for semantic contradictions, ambiguities, or conflicting requirements on overlapping file globs:
{}

Return ONLY a JSON array of objects (empty array [] if none):
[{{ "id": "semantic:...", "layer": "semantic", "severity": "warn", "title": "...", "detail": "...", "rule_ids": ["..."], "pack_refs": ["..."], "policy_slot": null, "suggested_resolution": "..." }}]"#,
        serde_json::to_string_pretty(&active_rules).unwrap_or_default()
    );

    let raw = match provider.kind.as_str() {
        "cli_codex" | "cli_claude" | "cli_gemini" => {
            cli_runner::run_cli_prompt(provider, &prompt, None).await?
        }
        _ => {
            api_runner::run_api_prompt(
                provider,
                "You audit software repository rule packs for semantic contradictions. Output ONLY JSON.",
                &prompt,
            )
            .await?
        }
    };

    let trimmed = raw.trim();
    if let Some(s) = trimmed.find('[')
        && let Some(e) = trimmed.rfind(']')
        && e >= s
        && let Ok(parsed) = serde_json::from_str::<Vec<RuleConflict>>(&trimmed[s..=e])
    {
        return Ok(parsed);
    }

    Ok(heuristic::heuristic_semantic_rule_lint(ruleset))
}

pub async fn test_provider(provider: &ProviderConfig) -> Result<String> {
    match provider.kind.as_str() {
        "demo_heuristic" => Ok("Instant bioinformatics heuristic engine ready (0ms latency, no API credits required).".into()),
        "cli_codex" | "cli_claude" | "cli_gemini" => {
            let reply = cli_runner::run_cli_prompt(
                provider,
                "Reply with exactly: APROCALYPSE_OK",
                None,
            )
            .await?;
            Ok(format!("CLI agent responded: {}", reply.lines().next().unwrap_or(&reply)))
        }
        _ => {
            let reply = api_runner::run_api_prompt(
                provider,
                "Connectivity check.",
                "Reply with exactly: APROCALYPSE_OK",
            )
            .await?;
            Ok(format!("API endpoint responded: {}", reply.lines().next().unwrap_or(&reply)))
        }
    }
}
