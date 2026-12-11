-- aPRocalypse initial SQLite schema (WAL mode enabled at connection time)

CREATE TABLE IF NOT EXISTS repositories (
    id TEXT PRIMARY KEY,
    owner TEXT NOT NULL,
    name TEXT NOT NULL,
    full_name TEXT NOT NULL UNIQUE,
    description TEXT NOT NULL DEFAULT '',
    source TEXT NOT NULL CHECK (source IN ('github', 'demo')),
    default_branch TEXT NOT NULL DEFAULT 'main',
    local_path TEXT,
    contributing_md TEXT NOT NULL DEFAULT '',
    rules_config_yaml TEXT NOT NULL DEFAULT '',
    synced_at TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS pull_requests (
    id TEXT PRIMARY KEY,
    repo_id TEXT NOT NULL REFERENCES repositories(id) ON DELETE CASCADE,
    number INTEGER NOT NULL,
    title TEXT NOT NULL,
    body TEXT NOT NULL DEFAULT '',
    author TEXT NOT NULL,
    author_association TEXT NOT NULL DEFAULT 'NONE',
    author_merged_prs INTEGER NOT NULL DEFAULT 0,
    state TEXT NOT NULL DEFAULT 'open',
    is_draft INTEGER NOT NULL DEFAULT 0,
    head_sha TEXT NOT NULL,
    head_ref TEXT NOT NULL DEFAULT '',
    base_branch TEXT NOT NULL DEFAULT 'main',
    ci_status TEXT NOT NULL DEFAULT 'unknown',
    additions INTEGER NOT NULL DEFAULT 0,
    deletions INTEGER NOT NULL DEFAULT 0,
    changed_files_count INTEGER NOT NULL DEFAULT 0,
    files_json TEXT NOT NULL DEFAULT '[]',
    linked_issues_json TEXT NOT NULL DEFAULT '[]',
    labels_json TEXT NOT NULL DEFAULT '[]',
    commits_count INTEGER NOT NULL DEFAULT 1,
    comments_count INTEGER NOT NULL DEFAULT 0,
    html_url TEXT NOT NULL DEFAULT '',
    static_flags_json TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(repo_id, number)
);

CREATE INDEX IF NOT EXISTS idx_prs_repo_state ON pull_requests(repo_id, state);

CREATE TABLE IF NOT EXISTS pr_relationships (
    id TEXT PRIMARY KEY,
    repo_id TEXT NOT NULL REFERENCES repositories(id) ON DELETE CASCADE,
    source_pr_id TEXT NOT NULL REFERENCES pull_requests(id) ON DELETE CASCADE,
    target_pr_id TEXT NOT NULL REFERENCES pull_requests(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('same_issue', 'file_collision', 'duplicate_intent', 'supersedes')),
    score REAL NOT NULL,
    shared_files_json TEXT NOT NULL DEFAULT '[]',
    shared_issues_json TEXT NOT NULL DEFAULT '[]',
    explanation TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_rel_repo ON pr_relationships(repo_id);

CREATE TABLE IF NOT EXISTS triage_runs (
    id TEXT PRIMARY KEY,
    pr_id TEXT NOT NULL REFERENCES pull_requests(id) ON DELETE CASCADE,
    head_sha TEXT NOT NULL,
    provider_id TEXT NOT NULL,
    provider_kind TEXT NOT NULL,
    model_or_cli TEXT NOT NULL,
    category TEXT NOT NULL CHECK (category IN (
        'fast_track_safe',
        'likely_good_needs_validation',
        'behavioral_algorithmic_change',
        'large_feature',
        'duplicate_competing',
        'policy_violation'
    )),
    confidence REAL NOT NULL,
    risk_score INTEGER NOT NULL,
    summary TEXT NOT NULL,
    key_concerns_json TEXT NOT NULL DEFAULT '[]',
    scientific_flags_json TEXT NOT NULL DEFAULT '[]',
    rule_evaluations_json TEXT NOT NULL DEFAULT '[]',
    suggested_questions_json TEXT NOT NULL DEFAULT '[]',
    suggested_gate_profiles_json TEXT NOT NULL DEFAULT '[]',
    delta_summary TEXT,
    raw_output TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_triage_pr_created ON triage_runs(pr_id, created_at DESC);

CREATE TABLE IF NOT EXISTS custom_rule_packs (
    id TEXT PRIMARY KEY,
    pack_ref TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    version TEXT NOT NULL DEFAULT '1.0.0',
    source_kind TEXT NOT NULL DEFAULT 'local',
    content_hash TEXT NOT NULL,
    yaml_content TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS validation_profiles (
    id TEXT PRIMARY KEY,
    profile_key TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    domain TEXT NOT NULL DEFAULT 'scientific',
    gate_type TEXT NOT NULL CHECK (gate_type IN (
        'reference_dataset',
        'numerical_equivalence',
        'benchmark_perf',
        'edge_case_suite',
        'domain_signoff'
    )),
    description TEXT NOT NULL DEFAULT '',
    default_dataset_name TEXT NOT NULL DEFAULT '',
    default_dataset_uri TEXT NOT NULL DEFAULT '',
    default_acceptance_criteria TEXT NOT NULL DEFAULT '',
    is_builtin INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS validation_gates (
    id TEXT PRIMARY KEY,
    pr_id TEXT NOT NULL REFERENCES pull_requests(id) ON DELETE CASCADE,
    profile_key TEXT,
    title TEXT NOT NULL,
    gate_type TEXT NOT NULL CHECK (gate_type IN (
        'reference_dataset',
        'numerical_equivalence',
        'benchmark_perf',
        'edge_case_suite',
        'domain_signoff'
    )),
    status TEXT NOT NULL DEFAULT 'required' CHECK (status IN ('required', 'in_progress', 'passed', 'waived')),
    dataset_name TEXT NOT NULL DEFAULT '',
    dataset_uri TEXT NOT NULL DEFAULT '',
    dataset_checksum TEXT NOT NULL DEFAULT '',
    acceptance_criteria TEXT NOT NULL DEFAULT '',
    assignee TEXT NOT NULL DEFAULT '',
    evidence_note TEXT NOT NULL DEFAULT '',
    synced_to_github INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_gates_pr ON validation_gates(pr_id);

CREATE TABLE IF NOT EXISTS reply_drafts (
    id TEXT PRIMARY KEY,
    pr_id TEXT NOT NULL REFERENCES pull_requests(id) ON DELETE CASCADE,
    intent TEXT NOT NULL CHECK (intent IN (
        'request_validation',
        'request_changes',
        'close_duplicate',
        'proof_of_understanding',
        'approve_note'
    )),
    body_markdown TEXT NOT NULL,
    cited_rule_keys_json TEXT NOT NULL DEFAULT '[]',
    included_gate_ids_json TEXT NOT NULL DEFAULT '[]',
    posted_at TEXT,
    github_comment_url TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_drafts_pr ON reply_drafts(pr_id);

CREATE TABLE IF NOT EXISTS provider_configs (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN (
        'cli_codex',
        'cli_claude',
        'cli_gemini',
        'api_anthropic',
        'api_openai',
        'api_gemini',
        'api_ollama',
        'demo_heuristic'
    )),
    model TEXT NOT NULL DEFAULT '',
    command_override TEXT,
    base_url TEXT,
    api_key_env TEXT,
    role TEXT NOT NULL DEFAULT 'both' CHECK (role IN ('fast_triage', 'deep_review', 'both')),
    enabled INTEGER NOT NULL DEFAULT 1,
    is_default INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS app_settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
