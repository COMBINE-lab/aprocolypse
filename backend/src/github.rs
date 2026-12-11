use anyhow::{Context, Result, bail};
use regex::Regex;
use reqwest::Client;
use serde_json::{Value, json};
use sqlx::SqlitePool;
use std::sync::OnceLock;
use std::time::Duration;
use tokio::process::Command;

use crate::db;
use crate::models::{GithubAuthStatus, PrFileDiff, PullRequest, Repository};
use crate::rule_packs;
use crate::scanner;

pub async fn resolve_github_token(pool: &SqlitePool) -> Option<(String, String)> {
    // 1. Saved PAT in local SQLite settings
    if let Ok(Some(pat)) = db::get_setting(pool, "github_token").await
        && !pat.trim().is_empty()
    {
        return Some((pat.trim().to_string(), "saved_pat".into()));
    }
    // 2. Environment variable
    if let Ok(tok) = std::env::var("GITHUB_TOKEN")
        && !tok.trim().is_empty()
    {
        return Some((tok.trim().to_string(), "env_token".into()));
    }
    // 3. `gh auth token` CLI auto-detection
    if let Ok(Ok(out)) = tokio::time::timeout(
        Duration::from_secs(4),
        Command::new("gh").args(["auth", "token"]).output(),
    )
    .await
        && out.status.success()
    {
        let tok = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !tok.is_empty() {
            return Some((tok, "gh_cli".into()));
        }
    }
    None
}

fn gh_client() -> Result<Client> {
    Ok(Client::builder()
        .user_agent("aPRocolypse/0.1")
        .timeout(Duration::from_secs(30))
        .build()?)
}

pub async fn check_github_auth(pool: &SqlitePool) -> GithubAuthStatus {
    let Some((token, source)) = resolve_github_token(pool).await else {
        return GithubAuthStatus {
            authenticated: false,
            source: "none".into(),
            login: None,
            note: "No GitHub token detected. Run `gh auth login`, set GITHUB_TOKEN, or paste a PAT below.".into(),
        };
    };

    let Ok(client) = gh_client() else {
        return GithubAuthStatus {
            authenticated: false,
            source,
            login: None,
            note: "Failed to initialize HTTP client.".into(),
        };
    };

    match client
        .get("https://api.github.com/user")
        .bearer_auth(&token)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {
            let v: Value = resp.json().await.unwrap_or_default();
            let login = v["login"].as_str().map(|s| s.to_string());
            GithubAuthStatus {
                authenticated: true,
                source: source.clone(),
                login: login.clone(),
                note: format!(
                    "Authenticated via {} as @{}.",
                    source,
                    login.as_deref().unwrap_or("unknown")
                ),
            }
        }
        Ok(resp) => GithubAuthStatus {
            authenticated: false,
            source,
            login: None,
            note: format!("GitHub API returned HTTP {} when validating token.", resp.status()),
        },
        Err(e) => GithubAuthStatus {
            authenticated: false,
            source: source.clone(),
            login: None,
            note: format!("Token detected ({source}), but GitHub API unreachable: {e}"),
        },
    }
}

fn extract_linked_issues(text: &str) -> Vec<i64> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"(?i)(?:fix(?:es|ed)?|close(?:s|d)?|resolve(?:s|d)?|ref(?:s)?|issue)\s*#(\d+)")
            .unwrap()
    });
    let mut ids: Vec<i64> = re
        .captures_iter(text)
        .filter_map(|c| c[1].parse::<i64>().ok())
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

async fn fetch_repo_text_file(
    client: &Client,
    token: Option<&str>,
    owner: &str,
    name: &str,
    path: &str,
) -> Option<String> {
    let url = format!("https://api.github.com/repos/{owner}/{name}/contents/{path}");
    let mut req = client
        .get(&url)
        .header("Accept", "application/vnd.github.raw+json");
    if let Some(t) = token {
        req = req.bearer_auth(t);
    }
    let resp = req.send().await.ok()?;
    if resp.status().is_success() {
        resp.text().await.ok()
    } else {
        None
    }
}

pub async fn sync_github_repository(
    pool: &SqlitePool,
    owner: &str,
    name: &str,
    max_prs: usize,
) -> Result<(Repository, usize)> {
    let token = resolve_github_token(pool).await.map(|(t, _)| t);
    let client = gh_client()?;

    let repo_url = format!("https://api.github.com/repos/{owner}/{name}");
    let mut req = client
        .get(&repo_url)
        .header("Accept", "application/vnd.github+json");
    if let Some(ref t) = token {
        req = req.bearer_auth(t);
    }
    let resp = req.send().await.context("failed to reach GitHub API")?;
    if !resp.status().is_success() {
        let status = resp.status();
        let txt = resp.text().await.unwrap_or_default();
        bail!("GitHub repo lookup failed ({status}): {txt}");
    }
    let repo_json: Value = resp.json().await?;

    let contributing = fetch_repo_text_file(&client, token.as_deref(), owner, name, "CONTRIBUTING.md")
        .await
        .unwrap_or_default();
    let rules_yaml = fetch_repo_text_file(
        &client,
        token.as_deref(),
        owner,
        name,
        ".aprocolypse/rules.yaml",
    )
    .await
    .unwrap_or_else(rule_packs::default_bioinformatics_repo_rules_yaml);

    let full_name = format!("{owner}/{name}");
    let now = chrono::Utc::now().to_rfc3339();

    // Reuse existing repo ID if already stored
    let existing = db::list_repositories(pool)
        .await?
        .into_iter()
        .find(|r| r.full_name.eq_ignore_ascii_case(&full_name));

    let repo = Repository {
        id: existing
            .as_ref()
            .map(|r| r.id.clone())
            .unwrap_or_else(|| format!("gh-{}", uuid::Uuid::new_v4())),
        owner: owner.into(),
        name: name.into(),
        full_name: full_name.clone(),
        description: repo_json["description"]
            .as_str()
            .unwrap_or("")
            .to_string(),
        source: "github".into(),
        default_branch: repo_json["default_branch"]
            .as_str()
            .unwrap_or("main")
            .to_string(),
        local_path: existing.and_then(|r| r.local_path),
        contributing_md: contributing,
        rules_config_yaml: rules_yaml,
        synced_at: Some(now.clone()),
        created_at: now.clone(),
    };
    db::upsert_repository(pool, &repo).await?;

    // Fetch open PRs
    let prs_url = format!(
        "https://api.github.com/repos/{owner}/{name}/pulls?state=open&per_page={}",
        max_prs.min(50)
    );
    let mut pr_req = client
        .get(&prs_url)
        .header("Accept", "application/vnd.github+json");
    if let Some(ref t) = token {
        pr_req = pr_req.bearer_auth(t);
    }
    let prs_resp = pr_req.send().await?;
    if !prs_resp.status().is_success() {
        bail!("Failed to list GitHub PRs: HTTP {}", prs_resp.status());
    }
    let pr_items: Vec<Value> = prs_resp.json().await?;
    let mut synced_count = 0usize;

    for item in pr_items {
        let number = item["number"].as_i64().unwrap_or(0);
        if number == 0 {
            continue;
        }
        let head_sha = item["head"]["sha"].as_str().unwrap_or("").to_string();

        // Fetch changed files + patches
        let files_url = format!(
            "https://api.github.com/repos/{owner}/{name}/pulls/{number}/files?per_page=50"
        );
        let mut f_req = client
            .get(&files_url)
            .header("Accept", "application/vnd.github+json");
        if let Some(ref t) = token {
            f_req = f_req.bearer_auth(t);
        }
        let files: Vec<PrFileDiff> = match f_req.send().await {
            Ok(r) if r.status().is_success() => r
                .json::<Vec<Value>>()
                .await
                .unwrap_or_default()
                .into_iter()
                .map(|fv| PrFileDiff {
                    path: fv["filename"].as_str().unwrap_or("").into(),
                    status: fv["status"].as_str().unwrap_or("modified").into(),
                    additions: fv["additions"].as_i64().unwrap_or(0),
                    deletions: fv["deletions"].as_i64().unwrap_or(0),
                    patch: fv["patch"].as_str().unwrap_or("").into(),
                })
                .collect(),
            _ => vec![],
        };

        // Fetch combined CI status
        let ci_status = if !head_sha.is_empty() {
            let checks_url = format!(
                "https://api.github.com/repos/{owner}/{name}/commits/{head_sha}/check-runs"
            );
            let mut c_req = client
                .get(&checks_url)
                .header("Accept", "application/vnd.github+json");
            if let Some(ref t) = token {
                c_req = c_req.bearer_auth(t);
            }
            match c_req.send().await {
                Ok(r) if r.status().is_success() => {
                    let cj: Value = r.json().await.unwrap_or_default();
                    let runs = cj["check_runs"].as_array().cloned().unwrap_or_default();
                    if runs.is_empty() {
                        "unknown".to_string()
                    } else if runs.iter().any(|cr| {
                        matches!(
                            cr["conclusion"].as_str(),
                            Some("failure") | Some("timed_out") | Some("action_required")
                        )
                    }) {
                        "failing".to_string()
                    } else if runs.iter().any(|cr| cr["status"].as_str() != Some("completed")) {
                        "pending".to_string()
                    } else {
                        "passing".to_string()
                    }
                }
                _ => "unknown".to_string(),
            }
        } else {
            "unknown".to_string()
        };

        let additions: i64 = files.iter().map(|f| f.additions).sum();
        let deletions: i64 = files.iter().map(|f| f.deletions).sum();
        let title = item["title"].as_str().unwrap_or("").to_string();
        let body = item["body"].as_str().unwrap_or("").to_string();
        let linked_issues = extract_linked_issues(&format!("{title}\n{body}"));
        let labels = item["labels"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|l| l["name"].as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();

        let mut pr = PullRequest {
            id: format!("{}-pr-{}", repo.id, number),
            repo_id: repo.id.clone(),
            number,
            title,
            body,
            author: item["user"]["login"].as_str().unwrap_or("unknown").into(),
            author_association: item["author_association"]
                .as_str()
                .unwrap_or("NONE")
                .into(),
            author_merged_prs: if matches!(
                item["author_association"].as_str(),
                Some("MEMBER") | Some("OWNER") | Some("COLLABORATOR")
            ) {
                10
            } else if item["author_association"].as_str() == Some("CONTRIBUTOR") {
                2
            } else {
                0
            },
            state: item["state"].as_str().unwrap_or("open").into(),
            is_draft: item["draft"].as_bool().unwrap_or(false),
            head_sha,
            head_ref: item["head"]["ref"].as_str().unwrap_or("").into(),
            base_branch: item["base"]["ref"].as_str().unwrap_or("main").into(),
            ci_status,
            additions,
            deletions,
            changed_files_count: files.len() as i64,
            files,
            linked_issues,
            labels,
            commits_count: item["commits"].as_i64().unwrap_or(1),
            comments_count: item["comments"].as_i64().unwrap_or(0),
            html_url: item["html_url"].as_str().unwrap_or("").into(),
            static_flags: vec![],
            created_at: item["created_at"].as_str().unwrap_or(&now).into(),
            updated_at: item["updated_at"].as_str().unwrap_or(&now).into(),
        };
        pr.static_flags = scanner::scan_pr(&pr);
        db::upsert_pull_request(pool, &pr).await?;
        synced_count += 1;
    }

    // Recompute PR collisions
    let all_prs = db::list_pull_requests(pool, &repo.id, false).await?;
    let rels = crate::collisions::compute_relationships(&repo.id, &all_prs);
    db::replace_relationships(pool, &repo.id, &rels).await?;

    Ok((repo, synced_count))
}

pub async fn post_pr_comment(
    pool: &SqlitePool,
    repo: &Repository,
    pr: &PullRequest,
    body_markdown: &str,
) -> Result<String> {
    if repo.source == "demo" {
        return Ok(format!(
            "https://github.com/{}/pull/{}#issuecomment-demo-{}",
            repo.full_name,
            pr.number,
            chrono::Utc::now().timestamp()
        ));
    }

    let (token, _) = resolve_github_token(pool)
        .await
        .context("GitHub authentication required to post comments.")?;
    let client = gh_client()?;
    let url = format!(
        "https://api.github.com/repos/{}/{}/issues/{}/comments",
        repo.owner, repo.name, pr.number
    );
    let resp = client
        .post(&url)
        .bearer_auth(&token)
        .header("Accept", "application/vnd.github+json")
        .json(&json!({ "body": body_markdown }))
        .send()
        .await?;

    if !resp.status().is_success() {
        let status = resp.status();
        let err = resp.text().await.unwrap_or_default();
        bail!("GitHub post comment failed ({status}): {err}");
    }
    let data: Value = resp.json().await?;
    Ok(data["html_url"].as_str().unwrap_or("").to_string())
}

pub async fn merge_github_pr(
    pool: &SqlitePool,
    repo: &Repository,
    pr: &PullRequest,
    merge_method: &str,
) -> Result<String> {
    if repo.source == "demo" {
        db::update_pr_state(pool, &pr.id, "merged").await?;
        return Ok(format!(
            "Simulated `{merge_method}` merge of demo PR #{} (no remote GitHub call made).",
            pr.number
        ));
    }

    let (token, _) = resolve_github_token(pool)
        .await
        .context("GitHub authentication required to merge PRs.")?;
    let client = gh_client()?;
    let url = format!(
        "https://api.github.com/repos/{}/{}/pulls/{}/merge",
        repo.owner, repo.name, pr.number
    );
    let resp = client
        .put(&url)
        .bearer_auth(&token)
        .header("Accept", "application/vnd.github+json")
        .json(&json!({
            "merge_method": merge_method,
            "sha": pr.head_sha
        }))
        .send()
        .await?;

    if !resp.status().is_success() {
        let status = resp.status();
        let err = resp.text().await.unwrap_or_default();
        bail!("GitHub merge failed ({status}): {err}");
    }
    db::update_pr_state(pool, &pr.id, "merged").await?;
    Ok(format!("Merged PR #{} on GitHub via {merge_method}.", pr.number))
}

pub async fn close_github_pr(
    pool: &SqlitePool,
    repo: &Repository,
    pr: &PullRequest,
) -> Result<String> {
    if repo.source == "demo" {
        db::update_pr_state(pool, &pr.id, "closed").await?;
        return Ok(format!("Simulated closing demo PR #{}.", pr.number));
    }

    let (token, _) = resolve_github_token(pool)
        .await
        .context("GitHub authentication required to close PRs.")?;
    let client = gh_client()?;
    let url = format!(
        "https://api.github.com/repos/{}/{}/pulls/{}",
        repo.owner, repo.name, pr.number
    );
    let resp = client
        .patch(&url)
        .bearer_auth(&token)
        .header("Accept", "application/vnd.github+json")
        .json(&json!({ "state": "closed" }))
        .send()
        .await?;

    if !resp.status().is_success() {
        let status = resp.status();
        let err = resp.text().await.unwrap_or_default();
        bail!("GitHub close PR failed ({status}): {err}");
    }
    db::update_pr_state(pool, &pr.id, "closed").await?;
    Ok(format!("Closed PR #{} on GitHub.", pr.number))
}
