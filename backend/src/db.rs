use anyhow::{Context, Result};
use sqlx::{
    Row, SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};
use std::str::FromStr;

use crate::models::{
    AuthorProvenance, PrComment, PrFileDiff, PrRelationship, ProviderConfig, PullRequest,
    ReplyDraft, Repository, RuleEvaluation, StaticFlag, TriageRun, ValidationGate,
    ValidationMetrics, ValidationProfile,
};

async fn ensure_column(pool: &SqlitePool, table: &str, col: &str, def: &str) -> Result<()> {
    let rows = sqlx::query(&format!("PRAGMA table_info({table})"))
        .fetch_all(pool)
        .await?;
    let exists = rows
        .iter()
        .any(|r| r.get::<String, _>("name").eq_ignore_ascii_case(col));
    if !exists {
        sqlx::query(&format!("ALTER TABLE {table} ADD COLUMN {col} {def}"))
            .execute(pool)
            .await?;
    }
    Ok(())
}

pub async fn init_db(db_path: &str) -> Result<SqlitePool> {
    if let Some(parent) = std::path::Path::new(db_path).parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }

    let options = SqliteConnectOptions::from_str(&format!("sqlite://{db_path}"))?
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true);

    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(options)
        .await
        .with_context(|| format!("failed to connect to sqlite database at {db_path}"))?;

    sqlx::raw_sql(include_str!("../migrations/0001_init.sql"))
        .execute(&pool)
        .await?;

    // Idempotent v0.2/v0.3 column upgrades so existing local DBs migrate smoothly
    ensure_column(&pool, "repositories", "rules_lock_json", "TEXT NOT NULL DEFAULT ''").await?;
    ensure_column(&pool, "pull_requests", "author_provenance_json", "TEXT NOT NULL DEFAULT '{}'").await?;
    ensure_column(&pool, "pull_requests", "github_check_status", "TEXT").await?;
    ensure_column(&pool, "pull_requests", "github_check_url", "TEXT").await?;
    ensure_column(&pool, "pull_requests", "synced_labels_json", "TEXT NOT NULL DEFAULT '[]'").await?;
    ensure_column(&pool, "pull_requests", "comments_json", "TEXT NOT NULL DEFAULT '[]'").await?;
    ensure_column(&pool, "triage_runs", "used_worktree", "INTEGER NOT NULL DEFAULT 0").await?;
    ensure_column(&pool, "validation_gates", "runner_kind", "TEXT NOT NULL DEFAULT 'none'").await?;
    ensure_column(&pool, "validation_gates", "runner_command", "TEXT NOT NULL DEFAULT ''").await?;
    ensure_column(&pool, "validation_gates", "runner_workflow", "TEXT NOT NULL DEFAULT ''").await?;
    ensure_column(&pool, "validation_gates", "last_run_at", "TEXT").await?;
    ensure_column(&pool, "validation_gates", "last_run_exit_code", "INTEGER").await?;
    ensure_column(&pool, "validation_gates", "last_run_output", "TEXT NOT NULL DEFAULT ''").await?;
    ensure_column(&pool, "validation_gates", "metrics_json", "TEXT NOT NULL DEFAULT '{}'").await?;
    ensure_column(&pool, "custom_rule_packs", "resolved_commit", "TEXT").await?;
    ensure_column(&pool, "custom_rule_packs", "source_url", "TEXT").await?;

    Ok(pool)
}

pub async fn list_repositories(pool: &SqlitePool) -> Result<Vec<Repository>> {
    let rows = sqlx::query(
        "SELECT id, owner, name, full_name, description, source, default_branch, local_path,
                contributing_md, rules_config_yaml, rules_lock_json, synced_at, created_at
         FROM repositories
         ORDER BY CASE WHEN source = 'demo' THEN 0 ELSE 1 END, created_at DESC",
    )
    .fetch_all(pool)
    .await?;

    Ok(rows.into_iter().map(row_to_repo).collect())
}

pub async fn get_repository(pool: &SqlitePool, repo_id: &str) -> Result<Option<Repository>> {
    let row = sqlx::query(
        "SELECT id, owner, name, full_name, description, source, default_branch, local_path,
                contributing_md, rules_config_yaml, rules_lock_json, synced_at, created_at
         FROM repositories WHERE id = ?",
    )
    .bind(repo_id)
    .fetch_optional(pool)
    .await?;

    Ok(row.map(row_to_repo))
}

fn row_to_repo(r: sqlx::sqlite::SqliteRow) -> Repository {
    Repository {
        id: r.get("id"),
        owner: r.get("owner"),
        name: r.get("name"),
        full_name: r.get("full_name"),
        description: r.get("description"),
        source: r.get("source"),
        default_branch: r.get("default_branch"),
        local_path: r.get("local_path"),
        contributing_md: r.get("contributing_md"),
        rules_config_yaml: r.get("rules_config_yaml"),
        rules_lock_json: r.get("rules_lock_json"),
        synced_at: r.get("synced_at"),
        created_at: r.get("created_at"),
    }
}

pub async fn upsert_repository(pool: &SqlitePool, repo: &Repository) -> Result<()> {
    sqlx::query(
        "INSERT INTO repositories (
            id, owner, name, full_name, description, source, default_branch, local_path,
            contributing_md, rules_config_yaml, rules_lock_json, synced_at, created_at
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET
            owner = excluded.owner,
            name = excluded.name,
            full_name = excluded.full_name,
            description = excluded.description,
            default_branch = excluded.default_branch,
            local_path = COALESCE(excluded.local_path, repositories.local_path),
            contributing_md = CASE WHEN excluded.contributing_md != '' THEN excluded.contributing_md ELSE repositories.contributing_md END,
            rules_config_yaml = CASE WHEN excluded.rules_config_yaml != '' THEN excluded.rules_config_yaml ELSE repositories.rules_config_yaml END,
            rules_lock_json = CASE WHEN excluded.rules_lock_json != '' THEN excluded.rules_lock_json ELSE repositories.rules_lock_json END,
            synced_at = excluded.synced_at",
    )
    .bind(&repo.id)
    .bind(&repo.owner)
    .bind(&repo.name)
    .bind(&repo.full_name)
    .bind(&repo.description)
    .bind(&repo.source)
    .bind(&repo.default_branch)
    .bind(&repo.local_path)
    .bind(&repo.contributing_md)
    .bind(&repo.rules_config_yaml)
    .bind(&repo.rules_lock_json)
    .bind(&repo.synced_at)
    .bind(&repo.created_at)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn update_repo_local_path(
    pool: &SqlitePool,
    repo_id: &str,
    local_path: Option<&str>,
) -> Result<()> {
    sqlx::query("UPDATE repositories SET local_path = ? WHERE id = ?")
        .bind(local_path)
        .bind(repo_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn update_repo_rules_yaml(
    pool: &SqlitePool,
    repo_id: &str,
    yaml: &str,
    lock_json: &str,
) -> Result<()> {
    sqlx::query("UPDATE repositories SET rules_config_yaml = ?, rules_lock_json = ? WHERE id = ?")
        .bind(yaml)
        .bind(lock_json)
        .bind(repo_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn list_pull_requests(
    pool: &SqlitePool,
    repo_id: &str,
    include_closed: bool,
) -> Result<Vec<PullRequest>> {
    let query = if include_closed {
        "SELECT * FROM pull_requests WHERE repo_id = ? ORDER BY number DESC"
    } else {
        "SELECT * FROM pull_requests WHERE repo_id = ? AND state = 'open' ORDER BY number DESC"
    };
    let rows = sqlx::query(query).bind(repo_id).fetch_all(pool).await?;
    Ok(rows.into_iter().map(row_to_pr).collect())
}

pub async fn list_all_pull_requests(
    pool: &SqlitePool,
    include_closed: bool,
) -> Result<Vec<PullRequest>> {
    let query = if include_closed {
        "SELECT * FROM pull_requests ORDER BY updated_at DESC, number DESC"
    } else {
        "SELECT * FROM pull_requests WHERE state = 'open' ORDER BY updated_at DESC, number DESC"
    };
    let rows = sqlx::query(query).fetch_all(pool).await?;
    Ok(rows.into_iter().map(row_to_pr).collect())
}

pub async fn update_pr_comments(
    pool: &SqlitePool,
    pr_id: &str,
    comments: &[PrComment],
) -> Result<()> {
    let now = chrono::Utc::now().to_rfc3339();
    sqlx::query(
        "UPDATE pull_requests SET comments_json = ?, comments_count = ?, updated_at = ? WHERE id = ?",
    )
    .bind(serde_json::to_string(comments)?)
    .bind(comments.len() as i64)
    .bind(&now)
    .bind(pr_id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn get_pull_request(pool: &SqlitePool, pr_id: &str) -> Result<Option<PullRequest>> {
    let row = sqlx::query("SELECT * FROM pull_requests WHERE id = ?")
        .bind(pr_id)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(row_to_pr))
}

fn row_to_pr(r: sqlx::sqlite::SqliteRow) -> PullRequest {
    let files_str: String = r.get("files_json");
    let issues_str: String = r.get("linked_issues_json");
    let labels_str: String = r.get("labels_json");
    let flags_str: String = r.get("static_flags_json");
    let prov_str: String = r.get("author_provenance_json");
    let synced_labels_str: String = r.get("synced_labels_json");
    let comments_str: String = r.get("comments_json");
    let is_draft_int: i64 = r.get("is_draft");
    PullRequest {
        id: r.get("id"),
        repo_id: r.get("repo_id"),
        number: r.get("number"),
        title: r.get("title"),
        body: r.get("body"),
        author: r.get("author"),
        author_association: r.get("author_association"),
        author_merged_prs: r.get("author_merged_prs"),
        author_provenance: serde_json::from_str::<AuthorProvenance>(&prov_str).unwrap_or_default(),
        state: r.get("state"),
        is_draft: is_draft_int != 0,
        head_sha: r.get("head_sha"),
        head_ref: r.get("head_ref"),
        base_branch: r.get("base_branch"),
        ci_status: r.get("ci_status"),
        additions: r.get("additions"),
        deletions: r.get("deletions"),
        changed_files_count: r.get("changed_files_count"),
        files: serde_json::from_str::<Vec<PrFileDiff>>(&files_str).unwrap_or_default(),
        linked_issues: serde_json::from_str::<Vec<i64>>(&issues_str).unwrap_or_default(),
        labels: serde_json::from_str::<Vec<String>>(&labels_str).unwrap_or_default(),
        commits_count: r.get("commits_count"),
        comments_count: r.get("comments_count"),
        comments: serde_json::from_str::<Vec<PrComment>>(&comments_str).unwrap_or_default(),
        html_url: r.get("html_url"),
        static_flags: serde_json::from_str::<Vec<StaticFlag>>(&flags_str).unwrap_or_default(),
        github_check_status: r.get("github_check_status"),
        github_check_url: r.get("github_check_url"),
        synced_labels: serde_json::from_str::<Vec<String>>(&synced_labels_str).unwrap_or_default(),
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
    }
}

pub async fn upsert_pull_request(pool: &SqlitePool, pr: &PullRequest) -> Result<()> {
    sqlx::query(
        "INSERT INTO pull_requests (
            id, repo_id, number, title, body, author, author_association, author_merged_prs,
            author_provenance_json, state, is_draft, head_sha, head_ref, base_branch, ci_status,
            additions, deletions, changed_files_count, files_json, linked_issues_json, labels_json,
            commits_count, comments_count, comments_json, html_url, static_flags_json,
            github_check_status, github_check_url, synced_labels_json, created_at, updated_at
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(repo_id, number) DO UPDATE SET
            title = excluded.title,
            body = excluded.body,
            author_association = excluded.author_association,
            author_merged_prs = excluded.author_merged_prs,
            author_provenance_json = excluded.author_provenance_json,
            state = excluded.state,
            is_draft = excluded.is_draft,
            head_sha = excluded.head_sha,
            head_ref = excluded.head_ref,
            base_branch = excluded.base_branch,
            ci_status = excluded.ci_status,
            additions = excluded.additions,
            deletions = excluded.deletions,
            changed_files_count = excluded.changed_files_count,
            files_json = excluded.files_json,
            linked_issues_json = excluded.linked_issues_json,
            labels_json = excluded.labels_json,
            commits_count = excluded.commits_count,
            comments_count = excluded.comments_count,
            comments_json = excluded.comments_json,
            static_flags_json = excluded.static_flags_json,
            updated_at = excluded.updated_at",
    )
    .bind(&pr.id)
    .bind(&pr.repo_id)
    .bind(pr.number)
    .bind(&pr.title)
    .bind(&pr.body)
    .bind(&pr.author)
    .bind(&pr.author_association)
    .bind(pr.author_merged_prs)
    .bind(serde_json::to_string(&pr.author_provenance)?)
    .bind(&pr.state)
    .bind(if pr.is_draft { 1 } else { 0 })
    .bind(&pr.head_sha)
    .bind(&pr.head_ref)
    .bind(&pr.base_branch)
    .bind(&pr.ci_status)
    .bind(pr.additions)
    .bind(pr.deletions)
    .bind(pr.changed_files_count)
    .bind(serde_json::to_string(&pr.files)?)
    .bind(serde_json::to_string(&pr.linked_issues)?)
    .bind(serde_json::to_string(&pr.labels)?)
    .bind(pr.commits_count)
    .bind(pr.comments_count)
    .bind(serde_json::to_string(&pr.comments)?)
    .bind(&pr.html_url)
    .bind(serde_json::to_string(&pr.static_flags)?)
    .bind(&pr.github_check_status)
    .bind(&pr.github_check_url)
    .bind(serde_json::to_string(&pr.synced_labels)?)
    .bind(&pr.created_at)
    .bind(&pr.updated_at)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn update_pr_state(pool: &SqlitePool, pr_id: &str, state: &str) -> Result<()> {
    let now = chrono::Utc::now().to_rfc3339();
    sqlx::query("UPDATE pull_requests SET state = ?, updated_at = ? WHERE id = ?")
        .bind(state)
        .bind(&now)
        .bind(pr_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn update_pr_github_sync(
    pool: &SqlitePool,
    pr_id: &str,
    check_status: &str,
    check_url: &str,
    synced_labels: &[String],
) -> Result<()> {
    let now = chrono::Utc::now().to_rfc3339();
    sqlx::query(
        "UPDATE pull_requests
         SET github_check_status = ?, github_check_url = ?, synced_labels_json = ?, updated_at = ?
         WHERE id = ?",
    )
    .bind(check_status)
    .bind(check_url)
    .bind(serde_json::to_string(synced_labels)?)
    .bind(&now)
    .bind(pr_id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn update_pr_static_flags(
    pool: &SqlitePool,
    pr_id: &str,
    flags: &[StaticFlag],
) -> Result<()> {
    sqlx::query("UPDATE pull_requests SET static_flags_json = ? WHERE id = ?")
        .bind(serde_json::to_string(flags)?)
        .bind(pr_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn replace_relationships(
    pool: &SqlitePool,
    repo_id: &str,
    rels: &[PrRelationship],
) -> Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM pr_relationships WHERE repo_id = ?")
        .bind(repo_id)
        .execute(&mut *tx)
        .await?;
    for rel in rels {
        sqlx::query(
            "INSERT INTO pr_relationships (
                id, repo_id, source_pr_id, target_pr_id, kind, score,
                shared_files_json, shared_issues_json, explanation, created_at
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&rel.id)
        .bind(&rel.repo_id)
        .bind(&rel.source_pr_id)
        .bind(&rel.target_pr_id)
        .bind(&rel.kind)
        .bind(rel.score)
        .bind(serde_json::to_string(&rel.shared_files)?)
        .bind(serde_json::to_string(&rel.shared_issues)?)
        .bind(&rel.explanation)
        .bind(&rel.created_at)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn list_relationships(pool: &SqlitePool, repo_id: &str) -> Result<Vec<PrRelationship>> {
    let rows = sqlx::query(
        "SELECT * FROM pr_relationships WHERE repo_id = ? ORDER BY score DESC",
    )
    .bind(repo_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(row_to_rel).collect())
}

pub async fn list_relationships_for_pr(
    pool: &SqlitePool,
    pr_id: &str,
) -> Result<Vec<PrRelationship>> {
    let rows = sqlx::query(
        "SELECT * FROM pr_relationships WHERE source_pr_id = ? OR target_pr_id = ? ORDER BY score DESC",
    )
    .bind(pr_id)
    .bind(pr_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(row_to_rel).collect())
}

fn row_to_rel(r: sqlx::sqlite::SqliteRow) -> PrRelationship {
    let files_str: String = r.get("shared_files_json");
    let issues_str: String = r.get("shared_issues_json");
    PrRelationship {
        id: r.get("id"),
        repo_id: r.get("repo_id"),
        source_pr_id: r.get("source_pr_id"),
        target_pr_id: r.get("target_pr_id"),
        kind: r.get("kind"),
        score: r.get("score"),
        shared_files: serde_json::from_str(&files_str).unwrap_or_default(),
        shared_issues: serde_json::from_str(&issues_str).unwrap_or_default(),
        explanation: r.get("explanation"),
        created_at: r.get("created_at"),
    }
}

pub async fn insert_triage_run(pool: &SqlitePool, run: &TriageRun) -> Result<()> {
    sqlx::query(
        "INSERT INTO triage_runs (
            id, pr_id, head_sha, provider_id, provider_kind, model_or_cli,
            category, confidence, risk_score, summary, key_concerns_json,
            scientific_flags_json, rule_evaluations_json, suggested_questions_json,
            suggested_gate_profiles_json, delta_summary, used_worktree, raw_output, created_at
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&run.id)
    .bind(&run.pr_id)
    .bind(&run.head_sha)
    .bind(&run.provider_id)
    .bind(&run.provider_kind)
    .bind(&run.model_or_cli)
    .bind(&run.category)
    .bind(run.confidence)
    .bind(run.risk_score)
    .bind(&run.summary)
    .bind(serde_json::to_string(&run.key_concerns)?)
    .bind(serde_json::to_string(&run.scientific_flags)?)
    .bind(serde_json::to_string(&run.rule_evaluations)?)
    .bind(serde_json::to_string(&run.suggested_questions)?)
    .bind(serde_json::to_string(&run.suggested_gate_profiles)?)
    .bind(&run.delta_summary)
    .bind(if run.used_worktree { 1 } else { 0 })
    .bind(&run.raw_output)
    .bind(&run.created_at)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn list_triage_runs_for_pr(pool: &SqlitePool, pr_id: &str) -> Result<Vec<TriageRun>> {
    let rows = sqlx::query(
        "SELECT * FROM triage_runs WHERE pr_id = ? ORDER BY created_at DESC",
    )
    .bind(pr_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(row_to_triage).collect())
}

pub async fn latest_triage_for_pr(pool: &SqlitePool, pr_id: &str) -> Result<Option<TriageRun>> {
    let row = sqlx::query(
        "SELECT * FROM triage_runs WHERE pr_id = ? ORDER BY created_at DESC LIMIT 1",
    )
    .bind(pr_id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(row_to_triage))
}

fn row_to_triage(r: sqlx::sqlite::SqliteRow) -> TriageRun {
    let concerns: String = r.get("key_concerns_json");
    let flags: String = r.get("scientific_flags_json");
    let evals: String = r.get("rule_evaluations_json");
    let questions: String = r.get("suggested_questions_json");
    let gates: String = r.get("suggested_gate_profiles_json");
    let wt: i64 = r.get("used_worktree");
    TriageRun {
        id: r.get("id"),
        pr_id: r.get("pr_id"),
        head_sha: r.get("head_sha"),
        provider_id: r.get("provider_id"),
        provider_kind: r.get("provider_kind"),
        model_or_cli: r.get("model_or_cli"),
        category: r.get("category"),
        confidence: r.get("confidence"),
        risk_score: r.get("risk_score"),
        summary: r.get("summary"),
        key_concerns: serde_json::from_str(&concerns).unwrap_or_default(),
        scientific_flags: serde_json::from_str::<Vec<StaticFlag>>(&flags).unwrap_or_default(),
        rule_evaluations: serde_json::from_str::<Vec<RuleEvaluation>>(&evals).unwrap_or_default(),
        suggested_questions: serde_json::from_str(&questions).unwrap_or_default(),
        suggested_gate_profiles: serde_json::from_str(&gates).unwrap_or_default(),
        delta_summary: r.get("delta_summary"),
        used_worktree: wt != 0,
        raw_output: r.get("raw_output"),
        created_at: r.get("created_at"),
    }
}

pub async fn list_validation_profiles(pool: &SqlitePool) -> Result<Vec<ValidationProfile>> {
    let rows = sqlx::query(
        "SELECT * FROM validation_profiles ORDER BY is_builtin DESC, domain ASC, name ASC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| ValidationProfile {
            id: r.get("id"),
            profile_key: r.get("profile_key"),
            name: r.get("name"),
            domain: r.get("domain"),
            gate_type: r.get("gate_type"),
            description: r.get("description"),
            default_dataset_name: r.get("default_dataset_name"),
            default_dataset_uri: r.get("default_dataset_uri"),
            default_acceptance_criteria: r.get("default_acceptance_criteria"),
            is_builtin: r.get::<i64, _>("is_builtin") != 0,
            created_at: r.get("created_at"),
        })
        .collect())
}

pub async fn upsert_validation_profile(
    pool: &SqlitePool,
    p: &ValidationProfile,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO validation_profiles (
            id, profile_key, name, domain, gate_type, description,
            default_dataset_name, default_dataset_uri, default_acceptance_criteria,
            is_builtin, created_at
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(profile_key) DO UPDATE SET
            name = excluded.name,
            domain = excluded.domain,
            gate_type = excluded.gate_type,
            description = excluded.description,
            default_dataset_name = excluded.default_dataset_name,
            default_dataset_uri = excluded.default_dataset_uri,
            default_acceptance_criteria = excluded.default_acceptance_criteria",
    )
    .bind(&p.id)
    .bind(&p.profile_key)
    .bind(&p.name)
    .bind(&p.domain)
    .bind(&p.gate_type)
    .bind(&p.description)
    .bind(&p.default_dataset_name)
    .bind(&p.default_dataset_uri)
    .bind(&p.default_acceptance_criteria)
    .bind(if p.is_builtin { 1 } else { 0 })
    .bind(&p.created_at)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn list_validation_gates_for_pr(
    pool: &SqlitePool,
    pr_id: &str,
) -> Result<Vec<ValidationGate>> {
    let rows = sqlx::query("SELECT * FROM validation_gates WHERE pr_id = ? ORDER BY created_at ASC")
        .bind(pr_id)
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().map(row_to_gate).collect())
}

pub async fn get_validation_gate(pool: &SqlitePool, gate_id: &str) -> Result<Option<ValidationGate>> {
    let row = sqlx::query("SELECT * FROM validation_gates WHERE id = ?")
        .bind(gate_id)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(row_to_gate))
}

fn row_to_gate(r: sqlx::sqlite::SqliteRow) -> ValidationGate {
    let metrics_str: String = r.get("metrics_json");
    ValidationGate {
        id: r.get("id"),
        pr_id: r.get("pr_id"),
        profile_key: r.get("profile_key"),
        title: r.get("title"),
        gate_type: r.get("gate_type"),
        status: r.get("status"),
        dataset_name: r.get("dataset_name"),
        dataset_uri: r.get("dataset_uri"),
        dataset_checksum: r.get("dataset_checksum"),
        acceptance_criteria: r.get("acceptance_criteria"),
        assignee: r.get("assignee"),
        evidence_note: r.get("evidence_note"),
        synced_to_github: r.get::<i64, _>("synced_to_github") != 0,
        runner_kind: r.get("runner_kind"),
        runner_command: r.get("runner_command"),
        runner_workflow: r.get("runner_workflow"),
        last_run_at: r.get("last_run_at"),
        last_run_exit_code: r.get("last_run_exit_code"),
        last_run_output: r.get("last_run_output"),
        metrics: serde_json::from_str::<ValidationMetrics>(&metrics_str).unwrap_or_default(),
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
    }
}

pub async fn upsert_validation_gate(pool: &SqlitePool, g: &ValidationGate) -> Result<()> {
    sqlx::query(
        "INSERT INTO validation_gates (
            id, pr_id, profile_key, title, gate_type, status, dataset_name,
            dataset_uri, dataset_checksum, acceptance_criteria, assignee,
            evidence_note, synced_to_github, runner_kind, runner_command,
            runner_workflow, last_run_at, last_run_exit_code, last_run_output,
            metrics_json, created_at, updated_at
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET
            title = excluded.title,
            gate_type = excluded.gate_type,
            status = excluded.status,
            dataset_name = excluded.dataset_name,
            dataset_uri = excluded.dataset_uri,
            dataset_checksum = excluded.dataset_checksum,
            acceptance_criteria = excluded.acceptance_criteria,
            assignee = excluded.assignee,
            evidence_note = excluded.evidence_note,
            synced_to_github = excluded.synced_to_github,
            runner_kind = excluded.runner_kind,
            runner_command = excluded.runner_command,
            runner_workflow = excluded.runner_workflow,
            last_run_at = excluded.last_run_at,
            last_run_exit_code = excluded.last_run_exit_code,
            last_run_output = excluded.last_run_output,
            metrics_json = excluded.metrics_json,
            updated_at = excluded.updated_at",
    )
    .bind(&g.id)
    .bind(&g.pr_id)
    .bind(&g.profile_key)
    .bind(&g.title)
    .bind(&g.gate_type)
    .bind(&g.status)
    .bind(&g.dataset_name)
    .bind(&g.dataset_uri)
    .bind(&g.dataset_checksum)
    .bind(&g.acceptance_criteria)
    .bind(&g.assignee)
    .bind(&g.evidence_note)
    .bind(if g.synced_to_github { 1 } else { 0 })
    .bind(&g.runner_kind)
    .bind(&g.runner_command)
    .bind(&g.runner_workflow)
    .bind(&g.last_run_at)
    .bind(g.last_run_exit_code)
    .bind(&g.last_run_output)
    .bind(serde_json::to_string(&g.metrics)?)
    .bind(&g.created_at)
    .bind(&g.updated_at)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn delete_validation_gate(pool: &SqlitePool, gate_id: &str) -> Result<()> {
    sqlx::query("DELETE FROM validation_gates WHERE id = ?")
        .bind(gate_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn list_reply_drafts_for_pr(pool: &SqlitePool, pr_id: &str) -> Result<Vec<ReplyDraft>> {
    let rows = sqlx::query("SELECT * FROM reply_drafts WHERE pr_id = ? ORDER BY updated_at DESC")
        .bind(pr_id)
        .fetch_all(pool)
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| ReplyDraft {
            id: r.get("id"),
            pr_id: r.get("pr_id"),
            intent: r.get("intent"),
            body_markdown: r.get("body_markdown"),
            cited_rule_keys: serde_json::from_str(&r.get::<String, _>("cited_rule_keys_json"))
                .unwrap_or_default(),
            included_gate_ids: serde_json::from_str(&r.get::<String, _>("included_gate_ids_json"))
                .unwrap_or_default(),
            posted_at: r.get("posted_at"),
            github_comment_url: r.get("github_comment_url"),
            created_at: r.get("created_at"),
            updated_at: r.get("updated_at"),
        })
        .collect())
}

pub async fn upsert_reply_draft(pool: &SqlitePool, d: &ReplyDraft) -> Result<()> {
    sqlx::query(
        "INSERT INTO reply_drafts (
            id, pr_id, intent, body_markdown, cited_rule_keys_json,
            included_gate_ids_json, posted_at, github_comment_url, created_at, updated_at
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET
            intent = excluded.intent,
            body_markdown = excluded.body_markdown,
            cited_rule_keys_json = excluded.cited_rule_keys_json,
            included_gate_ids_json = excluded.included_gate_ids_json,
            posted_at = excluded.posted_at,
            github_comment_url = excluded.github_comment_url,
            updated_at = excluded.updated_at",
    )
    .bind(&d.id)
    .bind(&d.pr_id)
    .bind(&d.intent)
    .bind(&d.body_markdown)
    .bind(serde_json::to_string(&d.cited_rule_keys)?)
    .bind(serde_json::to_string(&d.included_gate_ids)?)
    .bind(&d.posted_at)
    .bind(&d.github_comment_url)
    .bind(&d.created_at)
    .bind(&d.updated_at)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn list_providers(pool: &SqlitePool) -> Result<Vec<ProviderConfig>> {
    let rows = sqlx::query(
        "SELECT * FROM provider_configs ORDER BY is_default DESC, enabled DESC, name ASC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(row_to_provider).collect())
}

pub async fn get_provider(pool: &SqlitePool, id: &str) -> Result<Option<ProviderConfig>> {
    let row = sqlx::query("SELECT * FROM provider_configs WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(row_to_provider))
}

fn row_to_provider(r: sqlx::sqlite::SqliteRow) -> ProviderConfig {
    ProviderConfig {
        id: r.get("id"),
        name: r.get("name"),
        kind: r.get("kind"),
        model: r.get("model"),
        command_override: r.get("command_override"),
        base_url: r.get("base_url"),
        api_key_env: r.get("api_key_env"),
        role: r.get("role"),
        enabled: r.get::<i64, _>("enabled") != 0,
        is_default: r.get::<i64, _>("is_default") != 0,
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
    }
}

pub async fn upsert_provider(pool: &SqlitePool, p: &ProviderConfig) -> Result<()> {
    if p.is_default {
        sqlx::query("UPDATE provider_configs SET is_default = 0")
            .execute(pool)
            .await?;
    }
    sqlx::query(
        "INSERT INTO provider_configs (
            id, name, kind, model, command_override, base_url, api_key_env,
            role, enabled, is_default, created_at, updated_at
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET
            name = excluded.name,
            kind = excluded.kind,
            model = excluded.model,
            command_override = excluded.command_override,
            base_url = excluded.base_url,
            api_key_env = excluded.api_key_env,
            role = excluded.role,
            enabled = excluded.enabled,
            is_default = excluded.is_default,
            updated_at = excluded.updated_at",
    )
    .bind(&p.id)
    .bind(&p.name)
    .bind(&p.kind)
    .bind(&p.model)
    .bind(&p.command_override)
    .bind(&p.base_url)
    .bind(&p.api_key_env)
    .bind(&p.role)
    .bind(if p.enabled { 1 } else { 0 })
    .bind(if p.is_default { 1 } else { 0 })
    .bind(&p.created_at)
    .bind(&p.updated_at)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn delete_provider(pool: &SqlitePool, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM provider_configs WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn get_setting(pool: &SqlitePool, key: &str) -> Result<Option<String>> {
    let row = sqlx::query("SELECT value FROM app_settings WHERE key = ?")
        .bind(key)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(|r| r.get("value")))
}

pub async fn set_setting(pool: &SqlitePool, key: &str, value: &str) -> Result<()> {
    let now = chrono::Utc::now().to_rfc3339();
    sqlx::query(
        "INSERT INTO app_settings (key, value, updated_at) VALUES (?, ?, ?)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
    )
    .bind(key)
    .bind(value)
    .bind(&now)
    .execute(pool)
    .await?;
    Ok(())
}

pub struct StoredCustomPack {
    pub pack_ref: String,
    pub yaml_content: String,
    pub content_hash: String,
    pub resolved_commit: Option<String>,
    pub source_url: Option<String>,
}

pub async fn list_custom_rule_packs(pool: &SqlitePool) -> Result<Vec<StoredCustomPack>> {
    let rows = sqlx::query(
        "SELECT pack_ref, yaml_content, content_hash, resolved_commit, source_url
         FROM custom_rule_packs ORDER BY pack_ref ASC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| StoredCustomPack {
            pack_ref: r.get("pack_ref"),
            yaml_content: r.get("yaml_content"),
            content_hash: r.get("content_hash"),
            resolved_commit: r.get("resolved_commit"),
            source_url: r.get("source_url"),
        })
        .collect())
}

#[allow(clippy::too_many_arguments)]
pub async fn upsert_custom_rule_pack(
    pool: &SqlitePool,
    pack_ref: &str,
    name: &str,
    description: &str,
    version: &str,
    source_kind: &str,
    content_hash: &str,
    yaml_content: &str,
    resolved_commit: Option<&str>,
    source_url: Option<&str>,
) -> Result<()> {
    let now = chrono::Utc::now().to_rfc3339();
    let id = uuid::Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO custom_rule_packs (
            id, pack_ref, name, description, version, source_kind, content_hash,
            yaml_content, resolved_commit, source_url, created_at, updated_at
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(pack_ref) DO UPDATE SET
            name = excluded.name,
            description = excluded.description,
            version = excluded.version,
            source_kind = excluded.source_kind,
            content_hash = excluded.content_hash,
            yaml_content = excluded.yaml_content,
            resolved_commit = excluded.resolved_commit,
            source_url = excluded.source_url,
            updated_at = excluded.updated_at",
    )
    .bind(&id)
    .bind(pack_ref)
    .bind(name)
    .bind(description)
    .bind(version)
    .bind(source_kind)
    .bind(content_hash)
    .bind(yaml_content)
    .bind(resolved_commit)
    .bind(source_url)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;
    Ok(())
}
