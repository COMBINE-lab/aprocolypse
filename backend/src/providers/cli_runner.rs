use anyhow::{Context, Result, bail};
use std::path::Path;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use crate::models::{CliDetectionStatus, ProviderConfig};

fn candidate_paths(bin: &str) -> Vec<String> {
    let mut paths = vec![bin.to_string()];
    if let Ok(home) = std::env::var("HOME") {
        paths.push(format!("{home}/.local/bin/{bin}"));
        paths.push(format!("{home}/.cargo/bin/{bin}"));
    }
    paths.push(format!("/opt/homebrew/bin/{bin}"));
    paths.push(format!("/usr/local/bin/{bin}"));
    paths
}

pub async fn find_cli_binary(bin: &str, override_cmd: Option<&str>) -> Option<String> {
    if let Some(cmd) = override_cmd
        && !cmd.trim().is_empty()
    {
        return Some(cmd.trim().to_string());
    }
    for cand in candidate_paths(bin) {
        if cand.contains('/') {
            if std::path::Path::new(&cand).exists() {
                return Some(cand);
            }
        } else if let Ok(out) = Command::new("which").arg(&cand).output().await
            && out.status.success()
        {
            let found = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !found.is_empty() {
                return Some(found);
            }
        }
    }
    None
}

pub async fn detect_local_clis() -> Vec<CliDetectionStatus> {
    let specs = [
        ("codex", "cli_codex"),
        ("claude", "cli_claude"),
        ("gemini", "cli_gemini"),
    ];
    let mut results = Vec::new();
    for (bin, kind) in specs {
        let path = find_cli_binary(bin, None).await;
        let version = if let Some(ref p) = path {
            tokio::time::timeout(
                Duration::from_secs(4),
                Command::new(p).arg("--version").output(),
            )
            .await
            .ok()
            .and_then(|r| r.ok())
            .filter(|o| o.status.success())
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_string()
            })
        } else {
            None
        };
        results.push(CliDetectionStatus {
            tool: bin.into(),
            kind: kind.into(),
            installed: path.is_some(),
            path,
            version,
        });
    }
    results
}

/// Runs a local CLI coding agent in non-interactive, read-only prompt mode and returns stdout.
/// When `worktree_dir` is provided, executes inside the temporary detached PR head worktree
/// so the CLI agent can inspect surrounding call sites, definitions, and tests.
pub async fn run_cli_prompt(
    provider: &ProviderConfig,
    prompt: &str,
    worktree_dir: Option<&Path>,
) -> Result<String> {
    let default_bin = match provider.kind.as_str() {
        "cli_codex" => "codex",
        "cli_claude" => "claude",
        "cli_gemini" => "gemini",
        other => bail!("unsupported CLI provider kind: {other}"),
    };

    let bin = find_cli_binary(default_bin, provider.command_override.as_deref())
        .await
        .with_context(|| {
            format!(
                "CLI binary `{default_bin}` not found on PATH. Install it or set a custom path in Providers Settings."
            )
        })?;

    let mut cmd = Command::new(&bin);
    cmd.stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    if let Some(wt) = worktree_dir {
        cmd.current_dir(wt);
    }

    match provider.kind.as_str() {
        "cli_codex" => {
            cmd.arg("exec")
                .arg("--sandbox")
                .arg("read-only")
                .arg("--skip-git-repo-check");
            if let Some(wt) = worktree_dir {
                cmd.arg("-C").arg(wt);
            }
            if !provider.model.trim().is_empty() {
                cmd.arg("-m").arg(provider.model.trim());
            }
            cmd.arg("-");
        }
        "cli_claude" => {
            cmd.arg("-p").arg("--output-format").arg("text");
            if !provider.model.trim().is_empty() {
                cmd.arg("--model").arg(provider.model.trim());
            }
        }
        "cli_gemini" => {
            cmd.arg("-p").arg(prompt);
            if !provider.model.trim().is_empty() {
                cmd.arg("-m").arg(provider.model.trim());
            }
        }
        _ => {}
    }

    let mut child = cmd
        .spawn()
        .with_context(|| format!("failed to spawn CLI agent `{bin}`"))?;

    if provider.kind != "cli_gemini"
        && let Some(mut stdin) = child.stdin.take()
    {
        stdin.write_all(prompt.as_bytes()).await?;
        drop(stdin);
    }

    let output = tokio::time::timeout(Duration::from_secs(120), child.wait_with_output())
        .await
        .map_err(|_| anyhow::anyhow!("CLI agent `{bin}` timed out after 120s"))??;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!(
            "CLI agent `{bin}` exited with {}: {}",
            output.status,
            stderr.trim()
        );
    }

    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("CLI agent `{bin}` returned empty stdout (stderr: {})", stderr.trim());
    }
    Ok(text)
}
