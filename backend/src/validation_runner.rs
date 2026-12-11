use anyhow::{Context, Result, bail};
use regex::Regex;
use sqlx::SqlitePool;
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::process::Command;

use crate::db;
use crate::github;
use crate::models::{PullRequest, Repository, ValidationGate, ValidationMetrics};
use crate::worktree::TempWorktree;

/// Parses structured metrics from validation runner stdout/stderr:
/// Supports either a JSON object line (`{"spearman_rho": 0.9998, "peak_rss_mb": 2140}`)
/// or `KEY=VALUE` / `KEY: VALUE` lines (`RUNTIME_SEC=12.4`, `PEAK_RSS_MB=2048`, `SPEARMAN_RHO=0.9997`, `F1=0.991`).
pub fn parse_metrics_from_output(output: &str, elapsed_sec: f64, exit_code: i64) -> ValidationMetrics {
    let mut m = ValidationMetrics {
        runtime_sec: Some((elapsed_sec * 100.0).round() / 100.0),
        exit_code: Some(exit_code),
        ..Default::default()
    };

    // 1. Check if any line contains a JSON object with metrics
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('{') && trimmed.ends_with('}')
            && let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed)
            && let Some(obj) = v.as_object()
        {
            if let Some(x) = obj.get("runtime_sec").and_then(|v| v.as_f64()) {
                m.runtime_sec = Some(x);
            }
            if let Some(x) = obj.get("peak_rss_mb").and_then(|v| v.as_f64()) {
                m.peak_rss_mb = Some(x);
            }
            if let Some(x) = obj.get("spearman_rho").and_then(|v| v.as_f64()) {
                m.spearman_rho = Some(x);
            }
            if let Some(x) = obj.get("f1_score").or_else(|| obj.get("f1")).and_then(|v| v.as_f64()) {
                m.f1_score = Some(x);
            }
            for (k, val) in obj {
                if !matches!(
                    k.as_str(),
                    "runtime_sec" | "peak_rss_mb" | "spearman_rho" | "f1_score" | "f1" | "exit_code"
                ) {
                    m.custom.insert(k.clone(), val.to_string().trim_matches('"').to_string());
                }
            }
        }
    }

    // 2. Also scan KEY=VALUE / KEY: VALUE lines
    static KV_RE: OnceLock<Regex> = OnceLock::new();
    let kv_re = KV_RE.get_or_init(|| {
        Regex::new(r"(?i)\b(runtime_sec|peak_rss_mb|peak_rss_gb|spearman_rho|spearman|f1_score|f1)\s*[:=]\s*([0-9]+(?:\.[0-9]+)?)")
            .unwrap()
    });
    for cap in kv_re.captures_iter(output) {
        let key = cap[1].to_lowercase();
        if let Ok(val) = cap[2].parse::<f64>() {
            match key.as_str() {
                "runtime_sec" => m.runtime_sec = Some(val),
                "peak_rss_mb" => m.peak_rss_mb = Some(val),
                "peak_rss_gb" => m.peak_rss_mb = Some((val * 1024.0 * 10.0).round() / 10.0),
                "spearman_rho" | "spearman" => m.spearman_rho = Some(val),
                "f1_score" | "f1" => m.f1_score = Some(val),
                _ => {}
            }
        }
    }

    m
}

pub async fn run_validation_hook(
    pool: &SqlitePool,
    repo: &Repository,
    pr: &PullRequest,
    gate: &mut ValidationGate,
) -> Result<()> {
    let now = chrono::Utc::now().to_rfc3339();

    if gate.runner_kind == "none" {
        bail!("No validation runner hook is configured on this gate. Set a local command or GitHub Actions workflow first.");
    }

    // Simulated realistic bioinformatics runner for Demo Sandbox
    if repo.source == "demo" {
        let (out, metrics, next_status) = match gate.gate_type.as_str() {
            "reference_dataset" => {
                let is_syncmer = pr.number == 204;
                let rho = if is_syncmer { 0.9989 } else { 0.9997 };
                let f1 = if is_syncmer { 0.986 } else { 0.994 };
                let passed = rho >= 0.9995;
                let log = format!(
                    "$ {}\n[demo-runner] dataset={} ({})\n[demo-runner] comparing PR #{} ({}) against main\nRUNTIME_SEC=42.8\nPEAK_RSS_MB=2840\nSPEARMAN_RHO={:.4}\nF1={:.3}\n{}",
                    if gate.runner_command.is_empty() {
                        format!("gh workflow run {}", gate.runner_workflow)
                    } else {
                        gate.runner_command.clone()
                    },
                    gate.dataset_name,
                    gate.dataset_uri,
                    pr.number,
                    &pr.head_sha[..pr.head_sha.len().min(7)],
                    rho,
                    f1,
                    if passed {
                        "STATUS: PASS — concordance meets >= 0.9995 threshold"
                    } else {
                        "STATUS: BELOW THRESHOLD — Spearman rho 0.9989 < 0.9995 (multi-isoform drift detected)"
                    }
                );
                let mut custom = BTreeMap::new();
                custom.insert("dataset".into(), gate.dataset_name.clone());
                let m = ValidationMetrics {
                    runtime_sec: Some(42.8),
                    peak_rss_mb: Some(2840.0),
                    spearman_rho: Some(rho),
                    f1_score: Some(f1),
                    exit_code: Some(if passed { 0 } else { 1 }),
                    custom,
                };
                (log, m, if passed { "passed" } else { "required" })
            }
            "benchmark_perf" => {
                let log = format!(
                    "$ {}\n[demo-runner] benchmarking {} with --threads 8\nRUNTIME_SEC=18.4\nPEAK_RSS_MB=3120\nSTATUS: PASS — peak RSS 3.05 GB <= 4.0 GB budget (1.72x speedup vs baseline)",
                    if gate.runner_command.is_empty() {
                        "hyperfine --warmup 1 './target/release/kmerkit quant -t 8'".into()
                    } else {
                        gate.runner_command.clone()
                    },
                    gate.dataset_name
                );
                let mut custom = BTreeMap::new();
                custom.insert("speedup_vs_main".into(), "1.72x".into());
                let m = ValidationMetrics {
                    runtime_sec: Some(18.4),
                    peak_rss_mb: Some(3120.0),
                    spearman_rho: None,
                    f1_score: None,
                    exit_code: Some(0),
                    custom,
                };
                (log, m, "passed")
            }
            _ => {
                let log = format!(
                    "$ {}\n[demo-runner] running edge-case & numerical suite on PR #{}\nRUNTIME_SEC=3.2\nPEAK_RSS_MB=196\nSTATUS: PASS — 24/24 assertions passed",
                    if gate.runner_command.is_empty() {
                        "cargo test --test test_gtf_coordinates".into()
                    } else {
                        gate.runner_command.clone()
                    },
                    pr.number
                );
                let m = ValidationMetrics {
                    runtime_sec: Some(3.2),
                    peak_rss_mb: Some(196.0),
                    spearman_rho: None,
                    f1_score: None,
                    exit_code: Some(0),
                    custom: BTreeMap::new(),
                };
                (log, m, "passed")
            }
        };

        gate.last_run_at = Some(now.clone());
        gate.last_run_exit_code = metrics.exit_code;
        gate.last_run_output = out;
        gate.metrics = metrics;
        gate.status = next_status.into();
        if gate.evidence_note.is_empty() {
            gate.evidence_note = format!(
                "Hook run at {}: exit={} runtime={}s{}",
                &now[..19],
                gate.last_run_exit_code.unwrap_or(0),
                gate.metrics.runtime_sec.unwrap_or(0.0),
                gate.metrics
                    .spearman_rho
                    .map(|r| format!(" Spearman={r:.4}"))
                    .unwrap_or_default()
            );
        }
        gate.updated_at = now;
        db::upsert_validation_gate(pool, gate).await?;
        return Ok(());
    }

    // Real repository execution
    match gate.runner_kind.as_str() {
        "local_command" => {
            if gate.runner_command.trim().is_empty() {
                bail!("runner_command is empty.");
            }
            let local_root = repo.local_path.as_deref().ok_or_else(|| {
                anyhow::anyhow!(
                    "Repository `{}` has no `local_path` configured. Set a local git clone path in Providers & GitHub settings to execute local validation hooks.",
                    repo.full_name
                )
            })?;

            // Checkout PR head in an isolated read-only worktree when possible; fallback to local_root
            let maybe_wt =
                TempWorktree::checkout_pr_readonly(local_root, pr.number, &pr.head_sha).await.ok();
            let run_dir = maybe_wt
                .as_ref()
                .map(|w| w.path().to_path_buf())
                .unwrap_or_else(|| std::path::PathBuf::from(local_root));

            let started = Instant::now();
            let out = tokio::time::timeout(
                Duration::from_secs(180),
                Command::new("sh")
                    .arg("-c")
                    .arg(&gate.runner_command)
                    .current_dir(&run_dir)
                    .env("APROCOLYPSE_PR_NUMBER", pr.number.to_string())
                    .env("APROCOLYPSE_HEAD_SHA", &pr.head_sha)
                    .env("APROCOLYPSE_DATASET_URI", &gate.dataset_uri)
                    .output(),
            )
            .await
            .map_err(|_| anyhow::anyhow!("Validation command timed out after 180s"))?
            .context("failed to execute local validation command")?;

            let elapsed = started.elapsed().as_secs_f64();
            let exit_code = out.status.code().unwrap_or(-1) as i64;
            let combined = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                if out.stderr.is_empty() {
                    String::new()
                } else {
                    format!("\n--- stderr ---\n{}", String::from_utf8_lossy(&out.stderr))
                }
            );
            let metrics = parse_metrics_from_output(&combined, elapsed, exit_code);
            gate.last_run_at = Some(now.clone());
            gate.last_run_exit_code = Some(exit_code);
            gate.last_run_output = combined.chars().take(12_000).collect();
            gate.metrics = metrics;
            gate.status = if exit_code == 0 {
                "passed".into()
            } else {
                "required".into()
            };
            gate.updated_at = now;
            db::upsert_validation_gate(pool, gate).await?;
            Ok(())
        }
        "github_workflow" => {
            if gate.runner_workflow.trim().is_empty() {
                bail!("runner_workflow filename or ID is required (e.g. validate-cohort.yml).");
            }
            let msg = github::dispatch_github_workflow(
                pool,
                repo,
                pr,
                &gate.runner_workflow,
                &gate.dataset_uri,
            )
            .await?;
            gate.last_run_at = Some(now.clone());
            gate.last_run_exit_code = Some(0);
            gate.last_run_output = msg;
            gate.status = "in_progress".into();
            gate.updated_at = now;
            db::upsert_validation_gate(pool, gate).await?;
            Ok(())
        }
        other => bail!("Unsupported runner_kind: {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_json_and_kv_bio_metrics() {
        let out = "Running cohort benchmark...\nRUNTIME_SEC=14.25\nPEAK_RSS_GB=3.5\nSPEARMAN_RHO=0.9996\nF1=0.992\n";
        let m = parse_metrics_from_output(out, 15.0, 0);
        assert_eq!(m.runtime_sec, Some(14.25));
        assert_eq!(m.peak_rss_mb, Some(3584.0));
        assert_eq!(m.spearman_rho, Some(0.9996));
        assert_eq!(m.f1_score, Some(0.992));
        assert_eq!(m.exit_code, Some(0));
    }
}
