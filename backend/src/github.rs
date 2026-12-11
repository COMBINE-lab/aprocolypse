use anyhow::{Context, Result, bail};
use regex::Regex;
use reqwest::Client;
use serde_json::{Value, json};
use sqlx::SqlitePool;
use std::sync::OnceLock;
use std::time::Duration;
use tokio::process::Command;

use crate::db;
use crate::models::{
    AuthorProvenance, GithubAuthStatus, PrComment, PrFileDiff, ProvenanceSignal, PullRequest,
    Repository, RulePack, TriageRun, ValidationGate,
};
use crate::rule_packs::{self, RemotePackRef};
use crate::scanner;

pub async fn resolve_github_token(pool: &SqlitePool) -> Option<(String, String)> {
    if let Ok(Some(pat)) = db::get_setting(pool, "github_token").await
        && !pat.trim().is_empty()
    {
        return Some((pat.trim().to_string(), "saved_pat".into()));
    }
    if let Ok(tok) = std::env::var("GITHUB_TOKEN")
        && !tok.trim().is_empty()
    {
        return Some((tok.trim().to_string(), "env_token".into()));
    }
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
        .user_agent("aPRocalypse/0.2")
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

/// Builds non-blocking, informative contributor provenance signals.
/// Designed to surface spray-gun agent patterns softly without blocking first-time academic contributors.
pub fn build_provenance_signals(mut prov: AuthorProvenance) -> AuthorProvenance {
    let mut signals = Vec::new();

    if matches!(
        prov.association.as_str(),
        "MEMBER" | "OWNER" | "COLLABORATOR"
    ) {
        signals.push(ProvenanceSignal {
            code: "CORE_MEMBER".into(),
            label: "Core / Collaborator".into(),
            level: "positive".into(),
            detail: format!("@{} is a repository {}.", prov.login, prov.association.to_lowercase()),
        });
    } else if prov.repo_merged_prs >= 2 {
        signals.push(ProvenanceSignal {
            code: "RETURNING_CONTRIBUTOR".into(),
            label: format!("{} prior merged PRs", prov.repo_merged_prs),
            level: "positive".into(),
            detail: format!(
                "@{} has {} merged PR(s) in this repository ({} closed unmerged).",
                prov.login, prov.repo_merged_prs, prov.repo_closed_unmerged_prs
            ),
        });
    } else if prov.repo_merged_prs == 0 {
        signals.push(ProvenanceSignal {
            code: "FIRST_TIME_CONTRIBUTOR".into(),
            label: "First-time contributor".into(),
            level: "neutral".into(),
            detail: "No prior merged PRs in this repo. Treat warmly—many scientific OSS fixes come from domain researchers.".into(),
        });
    }

    if prov.participated_in_linked_issue {
        signals.push(ProvenanceSignal {
            code: "ISSUE_DISCUSSED".into(),
            label: "Discussed linked issue".into(),
            level: "positive".into(),
            detail: "Author engaged in a linked GitHub issue prior to submitting this PR.".into(),
        });
    }

    if let Some(recent_7d) = prov.recent_cross_repo_prs_7d
        && recent_7d >= 8
    {
        let rate_str = prov
            .cross_repo_merge_rate
            .map(|r| format!(" ({:.0}% merge rate)", r * 100.0))
            .unwrap_or_default();
        let low_rate = prov.cross_repo_merge_rate.map(|r| r < 0.25).unwrap_or(false);
        signals.push(ProvenanceSignal {
            code: "HIGH_CROSS_REPO_VELOCITY".into(),
            label: format!("{recent_7d} PRs / 7d across repos"),
            level: if low_rate { "caution" } else { "neutral" }.into(),
            detail: format!(
                "High cross-repository PR volume: {recent_7d} PRs opened in the last 7 days{rate_str}. Consider asking a quick proof-of-understanding question."
            ),
        });
    }

    if let Some(days) = prov.account_age_days
        && days < 30
    {
        signals.push(ProvenanceSignal {
            code: "NEW_GITHUB_ACCOUNT".into(),
            label: format!("Account age {days}d"),
            level: "neutral".into(),
            detail: format!("GitHub account was created {days} day(s) ago."),
        });
    }

    prov.signals = signals;
    prov
}

async fn fetch_author_provenance(
    client: &Client,
    token: Option<&str>,
    owner: &str,
    repo_name: &str,
    login: &str,
    association: &str,
    linked_issues: &[i64],
) -> AuthorProvenance {
    let mut prov = AuthorProvenance {
        login: login.to_string(),
        association: association.to_string(),
        repo_merged_prs: if matches!(association, "MEMBER" | "OWNER" | "COLLABORATOR") {
            10
        } else if association == "CONTRIBUTOR" {
            2
        } else {
            0
        },
        participated_in_linked_issue: !linked_issues.is_empty(),
        ..Default::default()
    };

    // Best-effort lightweight lookup of repo merged PR count + 7d cross-repo PR velocity (in parallel)
    let merged_q = format!(
        "https://api.github.com/search/issues?q=repo:{owner}/{repo_name}+is:pr+is:merged+author:{login}&per_page=1"
    );
    let week_ago = (chrono::Utc::now() - chrono::Duration::days(7))
        .format("%Y-%m-%d")
        .to_string();
    let recent_q = format!(
        "https://api.github.com/search/issues?q=is:pr+author:{login}+created:>={week_ago}&per_page=1"
    );

    let mut m_req = client
        .get(&merged_q)
        .header("Accept", "application/vnd.github+json");
    let mut r_req = client
        .get(&recent_q)
        .header("Accept", "application/vnd.github+json");
    if let Some(t) = token {
        m_req = m_req.bearer_auth(t);
        r_req = r_req.bearer_auth(t);
    }
    let (m_res, r_res) = tokio::join!(m_req.send(), r_req.send());
    if let Ok(resp) = m_res
        && resp.status().is_success()
        && let Ok(v) = resp.json::<Value>().await
        && let Some(cnt) = v["total_count"].as_i64()
    {
        prov.repo_merged_prs = cnt;
    }
    if let Ok(resp) = r_res
        && resp.status().is_success()
        && let Ok(v) = resp.json::<Value>().await
        && let Some(cnt) = v["total_count"].as_i64()
    {
        prov.recent_cross_repo_prs_7d = Some(cnt);
    }

    build_provenance_signals(prov)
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

/// Resolves a remote rule pack (`github:owner/repo/path@ref` or `https://...`),
/// pins its commit SHA and SHA-256 content digest, and caches it in `custom_rule_packs`.
pub async fn resolve_remote_pack(pool: &SqlitePool, pack_ref: &str) -> Result<RulePack> {
    let parsed = rule_packs::parse_remote_pack_ref(pack_ref)
        .with_context(|| format!("`{pack_ref}` is not a valid remote pack reference (use `github:owner/repo/path.yaml@ref` or `https://...`)"))?;
    let token = resolve_github_token(pool).await.map(|(t, _)| t);
    let client = gh_client()?;

    let (yaml_content, resolved_commit, source_url, source_kind) = match parsed {
        RemotePackRef::Github {
            owner,
            repo,
            path,
            git_ref,
        } => {
            // 1. Resolve exact commit SHA for `@ref`
            let commit_url = format!("https://api.github.com/repos/{owner}/{repo}/commits/{git_ref}");
            let mut c_req = client
                .get(&commit_url)
                .header("Accept", "application/vnd.github+json");
            if let Some(ref t) = token {
                c_req = c_req.bearer_auth(t);
            }
            let resolved_sha = match c_req.send().await {
                Ok(r) if r.status().is_success() => r
                    .json::<Value>()
                    .await
                    .ok()
                    .and_then(|v| v["sha"].as_str().map(String::from)),
                _ => None,
            };
            let fetch_ref = resolved_sha.as_deref().unwrap_or(&git_ref);

            // 2. Fetch raw YAML pinned at that exact SHA/ref
            let raw_url = format!(
                "https://api.github.com/repos/{owner}/{repo}/contents/{path}?ref={fetch_ref}"
            );
            let mut f_req = client
                .get(&raw_url)
                .header("Accept", "application/vnd.github.raw+json");
            if let Some(ref t) = token {
                f_req = f_req.bearer_auth(t);
            }
            let resp = f_req
                .send()
                .await
                .with_context(|| format!("failed to fetch remote pack `{pack_ref}`"))?;
            if !resp.status().is_success() {
                bail!(
                    "GitHub returned HTTP {} when fetching `{pack_ref}`",
                    resp.status()
                );
            }
            let body = resp.text().await?;
            let html_source = format!(
                "https://github.com/{owner}/{repo}/blob/{fetch_ref}/{path}"
            );
            (body, resolved_sha, Some(html_source), "github")
        }
        RemotePackRef::Url(url) => {
            let resp = client
                .get(&url)
                .send()
                .await
                .with_context(|| format!("failed to fetch rule pack URL `{url}`"))?;
            if !resp.status().is_success() {
                bail!("HTTP {} fetching rule pack `{url}`", resp.status());
            }
            let body = resp.text().await?;
            (body, None, Some(url), "url")
        }
    };

    let mut pack: RulePack = serde_yaml::from_str(&yaml_content)
        .with_context(|| format!("remote pack `{pack_ref}` is not valid RulePack YAML"))?;
    let sha256 = rule_packs::hash_yaml(&yaml_content);
    pack.pack_ref = pack_ref.to_string();
    pack.content_hash = sha256.clone();
    pack.is_builtin = false;
    pack.resolved_commit = resolved_commit.clone();
    pack.source_url = source_url.clone();

    db::upsert_custom_rule_pack(
        pool,
        &pack.pack_ref,
        &pack.name,
        &pack.description,
        &pack.version,
        source_kind,
        &sha256,
        &yaml_content,
        resolved_commit.as_deref(),
        source_url.as_deref(),
    )
    .await?;

    Ok(pack)
}

pub async fn fetch_pr_comments(
    client: &Client,
    token: Option<&str>,
    owner: &str,
    name: &str,
    number: i64,
) -> Vec<PrComment> {
    let mut all: Vec<PrComment> = Vec::new();

    // 1 & 2. Fetch issue-level PR discussion comments and inline review comments concurrently
    let issue_url = format!(
        "https://api.github.com/repos/{owner}/{name}/issues/{number}/comments?per_page=30"
    );
    let rev_url = format!(
        "https://api.github.com/repos/{owner}/{name}/pulls/{number}/comments?per_page=30"
    );
    let mut req = client
        .get(&issue_url)
        .header("Accept", "application/vnd.github+json");
    let mut r_req = client
        .get(&rev_url)
        .header("Accept", "application/vnd.github+json");
    if let Some(t) = token {
        req = req.bearer_auth(t);
        r_req = r_req.bearer_auth(t);
    }
    let (issue_resp, rev_resp) = tokio::join!(req.send(), r_req.send());
    if let Ok(resp) = issue_resp
        && resp.status().is_success()
        && let Ok(items) = resp.json::<Vec<Value>>().await
    {
        for c in items {
            all.push(PrComment {
                id: format!("ic-{}", c["id"].as_i64().unwrap_or(0)),
                author: c["user"]["login"].as_str().unwrap_or("unknown").into(),
                author_association: c["author_association"].as_str().unwrap_or("NONE").into(),
                body: c["body"].as_str().unwrap_or("").into(),
                created_at: c["created_at"].as_str().unwrap_or("").into(),
                html_url: c["html_url"].as_str().unwrap_or("").into(),
                is_review_comment: false,
                path: None,
            });
        }
    }
    if let Ok(resp) = rev_resp
        && resp.status().is_success()
        && let Ok(items) = resp.json::<Vec<Value>>().await
    {
        for c in items {
            all.push(PrComment {
                id: format!("rc-{}", c["id"].as_i64().unwrap_or(0)),
                author: c["user"]["login"].as_str().unwrap_or("unknown").into(),
                author_association: c["author_association"].as_str().unwrap_or("NONE").into(),
                body: c["body"].as_str().unwrap_or("").into(),
                created_at: c["created_at"].as_str().unwrap_or("").into(),
                html_url: c["html_url"].as_str().unwrap_or("").into(),
                is_review_comment: true,
                path: c["path"].as_str().map(String::from),
            });
        }
    }

    all.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    all
}

pub async fn refresh_comments_for_pr(
    pool: &SqlitePool,
    repo: &Repository,
    pr: &PullRequest,
) -> Result<Vec<PrComment>> {
    if repo.source == "demo" {
        return Ok(pr.comments.clone());
    }
    let token = resolve_github_token(pool).await.map(|(t, _)| t);
    let client = gh_client()?;
    let comments = fetch_pr_comments(&client, token.as_deref(), &repo.owner, &repo.name, pr.number).await;
    db::update_pr_comments(pool, &pr.id, &comments).await?;
    Ok(comments)
}

pub async fn sync_github_repository(
    pool: &SqlitePool,
    owner: &str,
    name: &str,
    max_prs: usize,
    local_path: Option<String>,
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

    let (contributing_opt, rules_opt) = tokio::join!(
        fetch_repo_text_file(&client, token.as_deref(), owner, name, "CONTRIBUTING.md"),
        fetch_repo_text_file(
            &client,
            token.as_deref(),
            owner,
            name,
            ".aprocalypse/rules.yaml",
        ),
    );
    let contributing = contributing_opt.unwrap_or_default();
    let rules_yaml = rules_opt.unwrap_or_else(rule_packs::default_bioinformatics_repo_rules_yaml);

    let canonical_owner = repo_json["owner"]["login"].as_str().unwrap_or(owner);
    let canonical_name = repo_json["name"].as_str().unwrap_or(name);
    let full_name = repo_json["full_name"]
        .as_str()
        .map(String::from)
        .unwrap_or_else(|| format!("{canonical_owner}/{canonical_name}"));
    let now = chrono::Utc::now().to_rfc3339();

    let existing = db::list_repositories(pool)
        .await?
        .into_iter()
        .find(|r| r.full_name.eq_ignore_ascii_case(&full_name));

    let repo = Repository {
        id: existing
            .as_ref()
            .map(|r| r.id.clone())
            .unwrap_or_else(|| format!("gh-{}", uuid::Uuid::new_v4())),
        owner: canonical_owner.into(),
        name: canonical_name.into(),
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
        local_path: local_path.or_else(|| existing.as_ref().and_then(|r| r.local_path.clone())),
        contributing_md: contributing,
        rules_config_yaml: rules_yaml,
        rules_lock_json: existing
            .as_ref()
            .map(|r| r.rules_lock_json.clone())
            .unwrap_or_default(),
        synced_at: Some(now.clone()),
        created_at: now.clone(),
    };
    db::upsert_repository(pool, &repo).await?;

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
    let previously_open = db::list_pull_requests(pool, &repo.id, false).await?;
    let mut synced_numbers: std::collections::HashSet<i64> = std::collections::HashSet::new();

    let pr_items: Vec<Value> = prs_resp.json().await?;
    let mut synced_count = 0usize;
    let mut provenance_cache: std::collections::HashMap<String, AuthorProvenance> =
        std::collections::HashMap::new();

    for item in pr_items {
        let number = item["number"].as_i64().unwrap_or(0);
        if number == 0 {
            continue;
        }
        synced_numbers.insert(number);
        let head_sha = item["head"]["sha"].as_str().unwrap_or("").to_string();
        let title = item["title"].as_str().unwrap_or("").to_string();
        let body = item["body"].as_str().unwrap_or("").to_string();
        let linked_issues = extract_linked_issues(&format!("{title}\n{body}"));
        let author = item["user"]["login"]
            .as_str()
            .unwrap_or("unknown")
            .to_string();
        let assoc = item["author_association"]
            .as_str()
            .unwrap_or("NONE")
            .to_string();

        let files_fut = async {
            let files_url = format!(
                "https://api.github.com/repos/{owner}/{name}/pulls/{number}/files?per_page=50"
            );
            let mut f_req = client
                .get(&files_url)
                .header("Accept", "application/vnd.github+json");
            if let Some(ref t) = token {
                f_req = f_req.bearer_auth(t);
            }
            match f_req.send().await {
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
                    .collect::<Vec<PrFileDiff>>(),
                _ => vec![],
            }
        };

        let ci_fut = async {
            if head_sha.is_empty() {
                return "unknown".to_string();
            }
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
        };

        let cached_prov = provenance_cache.get(&author).cloned();
        let prov_fut = async {
            if let Some(mut base) = cached_prov {
                base.participated_in_linked_issue = !linked_issues.is_empty();
                build_provenance_signals(base)
            } else {
                fetch_author_provenance(
                    &client,
                    token.as_deref(),
                    owner,
                    name,
                    &author,
                    &assoc,
                    &linked_issues,
                )
                .await
            }
        };

        let comments_fut = fetch_pr_comments(&client, token.as_deref(), owner, name, number);

        let (files, ci_status, provenance, comments) =
            tokio::join!(files_fut, ci_fut, prov_fut, comments_fut);
        provenance_cache
            .entry(author.clone())
            .or_insert_with(|| provenance.clone());

        let additions: i64 = files.iter().map(|f| f.additions).sum();
        let deletions: i64 = files.iter().map(|f| f.deletions).sum();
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
            author,
            author_association: assoc,
            author_merged_prs: provenance.repo_merged_prs,
            author_provenance: provenance,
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
            comments_count: comments.len() as i64,
            comments,
            html_url: item["html_url"].as_str().unwrap_or("").into(),
            static_flags: vec![],
            github_check_status: None,
            github_check_url: None,
            synced_labels: vec![],
            created_at: item["created_at"].as_str().unwrap_or(&now).into(),
            updated_at: item["updated_at"].as_str().unwrap_or(&now).into(),
        };
        pr.static_flags = scanner::scan_pr(&pr);
        db::upsert_pull_request(pool, &pr).await?;
        synced_count += 1;
    }

    // Reconcile previously-cached open PRs that were not returned in the current open PR list
    // so PRs merged or closed on GitHub disappear from the open triage queue and collision map.
    for old_pr in previously_open {
        if synced_numbers.contains(&old_pr.number) {
            continue;
        }
        let pr_url = format!(
            "https://api.github.com/repos/{canonical_owner}/{canonical_name}/pulls/{}",
            old_pr.number
        );
        let mut p_req = client
            .get(&pr_url)
            .header("Accept", "application/vnd.github+json");
        if let Some(ref t) = token {
            p_req = p_req.bearer_auth(t);
        }
        if let Ok(resp) = p_req.send().await
            && resp.status().is_success()
            && let Ok(v) = resp.json::<Value>().await
        {
            let remote_state = v["state"].as_str().unwrap_or("open");
            let is_merged =
                v["merged"].as_bool().unwrap_or(false) || v["merged_at"].as_str().is_some();
            if is_merged {
                db::update_pr_state(pool, &old_pr.id, "merged").await?;
            } else if remote_state == "closed" {
                db::update_pr_state(pool, &old_pr.id, "closed").await?;
            }
        }
    }

    let all_prs = db::list_pull_requests(pool, &repo.id, false).await?;
    let rels = crate::collisions::compute_relationships(&repo.id, &all_prs);
    db::replace_relationships(pool, &repo.id, &rels).await?;

    Ok((repo, synced_count))
}

/// Mirrors validation gates to a GitHub commit status (`aprocalypse/validation-gates`)
/// and applies structured triage/gate labels on maintainer approval.
#[allow(clippy::too_many_arguments)]
pub async fn sync_pr_status_and_labels(
    pool: &SqlitePool,
    repo: &Repository,
    pr: &PullRequest,
    latest_triage: Option<&TriageRun>,
    gates: &[ValidationGate],
    collision_count: usize,
    sync_status: bool,
    sync_labels: bool,
) -> Result<(String, String, Vec<String>)> {
    let total = gates.len();
    let satisfied = gates
        .iter()
        .filter(|g| g.status == "passed" || g.status == "waived")
        .count();
    let check_state = if total == 0 || satisfied == total {
        "success"
    } else {
        "pending"
    };
    let description = if total == 0 {
        "aPRocalypse: no open validation gates".to_string()
    } else {
        format!("aPRocalypse: {satisfied}/{total} validation gate(s) satisfied")
    };

    let mut labels_to_apply: Vec<String> = Vec::new();
    if let Some(t) = latest_triage {
        let lane_label = match t.category.as_str() {
            "fast_track_safe" => "triage:fast-track",
            "likely_good_needs_validation" => "triage:needs-validation",
            "behavioral_algorithmic_change" => "triage:algorithmic",
            "large_feature" => "triage:large-feature",
            "duplicate_competing" => "triage:competing",
            "policy_violation" => "triage:policy-violation",
            _ => "triage:reviewed",
        };
        labels_to_apply.push(lane_label.into());
    }
    if total > 0 {
        labels_to_apply.push(if satisfied == total {
            "gates:passed".into()
        } else {
            "gates:required".into()
        });
    }
    if collision_count > 0 {
        labels_to_apply.push("pr:collision".into());
    }

    if repo.source == "demo" {
        let url = format!(
            "https://github.com/{}/pull/{}/checks#aprocalypse-demo",
            repo.full_name, pr.number
        );
        let applied = if sync_labels {
            labels_to_apply.clone()
        } else {
            pr.synced_labels.clone()
        };
        db::update_pr_github_sync(pool, &pr.id, check_state, &url, &applied).await?;
        return Ok((check_state.into(), url, applied));
    }

    let (token, _) = resolve_github_token(pool)
        .await
        .context("GitHub authentication required to sync commit status and labels.")?;
    let client = gh_client()?;

    let mut status_url = pr.github_check_url.clone().unwrap_or_default();
    if sync_status {
        let url = format!(
            "https://api.github.com/repos/{}/{}/statuses/{}",
            repo.owner, repo.name, pr.head_sha
        );
        let resp = client
            .post(&url)
            .bearer_auth(&token)
            .header("Accept", "application/vnd.github+json")
            .json(&json!({
                "state": check_state,
                "context": "aprocalypse/validation-gates",
                "description": description,
                "target_url": pr.html_url
            }))
            .send()
            .await?;
        if !resp.status().is_success() {
            let err = resp.text().await.unwrap_or_default();
            bail!("GitHub commit status sync failed: {err}");
        }
        status_url = format!("{}/checks", pr.html_url);
    }

    let applied_labels = if sync_labels && !labels_to_apply.is_empty() {
        let url = format!(
            "https://api.github.com/repos/{}/{}/issues/{}/labels",
            repo.owner, repo.name, pr.number
        );
        let resp = client
            .post(&url)
            .bearer_auth(&token)
            .header("Accept", "application/vnd.github+json")
            .json(&json!({ "labels": labels_to_apply }))
            .send()
            .await?;
        if !resp.status().is_success() {
            let err = resp.text().await.unwrap_or_default();
            bail!("GitHub label sync failed: {err}");
        }
        labels_to_apply
    } else {
        pr.synced_labels.clone()
    };

    db::update_pr_github_sync(pool, &pr.id, check_state, &status_url, &applied_labels).await?;
    Ok((check_state.into(), status_url, applied_labels))
}

pub async fn dispatch_github_workflow(
    pool: &SqlitePool,
    repo: &Repository,
    pr: &PullRequest,
    workflow: &str,
    dataset_uri: &str,
) -> Result<String> {
    let (token, _) = resolve_github_token(pool)
        .await
        .context("GitHub authentication required to dispatch GitHub Actions workflows.")?;
    let client = gh_client()?;
    let url = format!(
        "https://api.github.com/repos/{}/{}/actions/workflows/{}/dispatches",
        repo.owner, repo.name, workflow
    );
    let resp = client
        .post(&url)
        .bearer_auth(&token)
        .header("Accept", "application/vnd.github+json")
        .json(&json!({
            "ref": repo.default_branch,
            "inputs": {
                "pr_number": pr.number.to_string(),
                "head_sha": pr.head_sha,
                "dataset_uri": dataset_uri
            }
        }))
        .send()
        .await?;
    if !resp.status().is_success() {
        let status = resp.status();
        let err = resp.text().await.unwrap_or_default();
        bail!("GitHub workflow dispatch failed ({status}): {err}");
    }
    Ok(format!(
        "Dispatched workflow `{workflow}` on `{}` for PR #{} ({}).",
        repo.full_name, pr.number, pr.head_sha
    ))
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
