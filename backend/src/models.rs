use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Repository {
    pub id: String,
    pub owner: String,
    pub name: String,
    pub full_name: String,
    pub description: String,
    pub source: String, // "github" | "demo"
    pub default_branch: String,
    pub local_path: Option<String>,
    pub contributing_md: String,
    pub rules_config_yaml: String,
    pub synced_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrFileDiff {
    pub path: String,
    pub status: String, // "added" | "modified" | "removed" | "renamed"
    pub additions: i64,
    pub deletions: i64,
    pub patch: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StaticFlag {
    pub code: String,
    pub title: String,
    pub severity: String, // "blocker" | "warn" | "info"
    pub category: String, // "tolerance_weakening" | "coordinate_hazard" | "silent_default" | "claim_mismatch" | "ai_disclosure" | "scope_sprawl"
    pub file: Option<String>,
    pub line: Option<i64>,
    pub evidence: String,
    pub rule_hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PullRequest {
    pub id: String,
    pub repo_id: String,
    pub number: i64,
    pub title: String,
    pub body: String,
    pub author: String,
    pub author_association: String,
    pub author_merged_prs: i64,
    pub state: String, // "open" | "merged" | "closed"
    pub is_draft: bool,
    pub head_sha: String,
    pub head_ref: String,
    pub base_branch: String,
    pub ci_status: String, // "passing" | "failing" | "pending" | "unknown"
    pub additions: i64,
    pub deletions: i64,
    pub changed_files_count: i64,
    pub files: Vec<PrFileDiff>,
    pub linked_issues: Vec<i64>,
    pub labels: Vec<String>,
    pub commits_count: i64,
    pub comments_count: i64,
    pub html_url: String,
    pub static_flags: Vec<StaticFlag>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TriageCategory {
    FastTrackSafe,
    LikelyGoodNeedsValidation,
    BehavioralAlgorithmicChange,
    LargeFeature,
    DuplicateCompeting,
    PolicyViolation,
}

impl TriageCategory {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::FastTrackSafe => "fast_track_safe",
            Self::LikelyGoodNeedsValidation => "likely_good_needs_validation",
            Self::BehavioralAlgorithmicChange => "behavioral_algorithmic_change",
            Self::LargeFeature => "large_feature",
            Self::DuplicateCompeting => "duplicate_competing",
            Self::PolicyViolation => "policy_violation",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "fast_track_safe" => Self::FastTrackSafe,
            "likely_good_needs_validation" => Self::LikelyGoodNeedsValidation,
            "behavioral_algorithmic_change" => Self::BehavioralAlgorithmicChange,
            "large_feature" => Self::LargeFeature,
            "duplicate_competing" => Self::DuplicateCompeting,
            "policy_violation" => Self::PolicyViolation,
            _ => Self::LikelyGoodNeedsValidation,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleEvaluation {
    pub rule_id: String,
    pub rule_title: String,
    pub severity: String, // "blocker" | "warn" | "info"
    pub status: String,   // "pass" | "warn" | "fail" | "not_applicable"
    pub evidence: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TriageRun {
    pub id: String,
    pub pr_id: String,
    pub head_sha: String,
    pub provider_id: String,
    pub provider_kind: String,
    pub model_or_cli: String,
    pub category: String,
    pub confidence: f64,
    pub risk_score: i64,
    pub summary: String,
    pub key_concerns: Vec<String>,
    pub scientific_flags: Vec<StaticFlag>,
    pub rule_evaluations: Vec<RuleEvaluation>,
    pub suggested_questions: Vec<String>,
    pub suggested_gate_profiles: Vec<String>,
    pub delta_summary: Option<String>,
    pub raw_output: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrRelationship {
    pub id: String,
    pub repo_id: String,
    pub source_pr_id: String,
    pub target_pr_id: String,
    pub kind: String, // "same_issue" | "file_collision" | "duplicate_intent" | "supersedes"
    pub score: f64,
    pub shared_files: Vec<String>,
    pub shared_issues: Vec<i64>,
    pub explanation: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollisionCluster {
    pub id: String,
    pub label: String,
    pub primary_reason: String,
    pub pr_ids: Vec<String>,
    pub shared_files: Vec<String>,
    pub shared_issues: Vec<i64>,
    pub recommended_pr_id: Option<String>,
    pub recommendation_reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidationProfile {
    pub id: String,
    pub profile_key: String,
    pub name: String,
    pub domain: String,
    pub gate_type: String,
    pub description: String,
    pub default_dataset_name: String,
    pub default_dataset_uri: String,
    pub default_acceptance_criteria: String,
    pub is_builtin: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidationGate {
    pub id: String,
    pub pr_id: String,
    pub profile_key: Option<String>,
    pub title: String,
    pub gate_type: String, // "reference_dataset" | "numerical_equivalence" | "benchmark_perf" | "edge_case_suite" | "domain_signoff"
    pub status: String,    // "required" | "in_progress" | "passed" | "waived"
    pub dataset_name: String,
    pub dataset_uri: String,
    pub dataset_checksum: String,
    pub acceptance_criteria: String,
    pub assignee: String,
    pub evidence_note: String,
    pub synced_to_github: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplyDraft {
    pub id: String,
    pub pr_id: String,
    pub intent: String, // "request_validation" | "request_changes" | "close_duplicate" | "proof_of_understanding" | "approve_note"
    pub body_markdown: String,
    pub cited_rule_keys: Vec<String>,
    pub included_gate_ids: Vec<String>,
    pub posted_at: Option<String>,
    pub github_comment_url: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub model: String,
    pub command_override: Option<String>,
    pub base_url: Option<String>,
    pub api_key_env: Option<String>,
    pub role: String, // "fast_triage" | "deep_review" | "both"
    pub enabled: bool,
    pub is_default: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CliDetectionStatus {
    pub tool: String,
    pub kind: String,
    pub installed: bool,
    pub path: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GithubAuthStatus {
    pub authenticated: bool,
    pub source: String, // "gh_cli" | "env_token" | "saved_pat" | "none"
    pub login: Option<String>,
    pub note: String,
}

// ---------- Composable Rule Packs & Conflict Detection ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleDefinition {
    pub id: String, // namespaced e.g. "bio/coordinate-bounds"
    pub title: String,
    pub description: String,
    pub severity: String,   // "blocker" | "warn" | "info"
    pub category: String,   // "scientific_integrity" | "bioinformatics" | "testing" | "ai_disclosure" | "intake"
    pub check_type: String, // "deterministic" | "llm" | "hybrid"
    #[serde(default)]
    pub path_globs: Vec<String>,
    #[serde(default)]
    pub exclude_paths: Vec<String>,
    #[serde(default)]
    pub policy_slot: Option<String>,
    #[serde(default)]
    pub policy_value: Option<String>,
    #[serde(default)]
    pub params: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub suggested_gate_profile: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RulePack {
    pub pack_ref: String, // e.g. "builtin:bioinformatics"
    pub name: String,
    pub version: String,
    pub description: String,
    #[serde(default)]
    pub domain: String,
    #[serde(default)]
    pub default_exclude_paths: Vec<String>,
    #[serde(default)]
    pub rules: Vec<RuleDefinition>,
    #[serde(default)]
    pub is_builtin: bool,
    #[serde(default)]
    pub content_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RuleOverride {
    #[serde(default)]
    pub severity: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub policy_value: Option<String>,
    #[serde(default)]
    pub path_globs: Option<Vec<String>>,
    #[serde(default)]
    pub params: Option<BTreeMap<String, serde_json::Value>>,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RepoRulesConfig {
    #[serde(default = "default_schema_version")]
    pub version: String,
    #[serde(default)]
    pub extends: Vec<String>,
    #[serde(default)]
    pub exclude_paths: Vec<String>,
    #[serde(default)]
    pub overrides: BTreeMap<String, RuleOverride>,
    #[serde(default)]
    pub disable: Vec<String>,
    #[serde(default)]
    pub rules: Vec<RuleDefinition>,
}

fn default_schema_version() -> String {
    "1".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedRule {
    pub rule: RuleDefinition,
    pub source_pack: String,
    pub overridden_by: Option<String>,
    pub effective_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleConflict {
    pub id: String,
    pub layer: String,    // "structural" | "policy_slot" | "semantic"
    pub severity: String, // "error" | "warn"
    pub title: String,
    pub detail: String,
    pub rule_ids: Vec<String>,
    pub pack_refs: Vec<String>,
    pub policy_slot: Option<String>,
    pub suggested_resolution: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedRuleset {
    pub config: RepoRulesConfig,
    pub active_packs: Vec<RulePackSummary>,
    pub rules: Vec<ResolvedRule>,
    pub conflicts: Vec<RuleConflict>,
    pub lock_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RulePackSummary {
    pub pack_ref: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub domain: String,
    pub rule_count: usize,
    pub is_builtin: bool,
    pub content_hash: String,
}

// ---------- Enriched API Response Shapes ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MergeCheck {
    pub key: String,
    pub label: String,
    pub passed: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MergePreflight {
    pub safe_to_merge: bool,
    pub checks: Vec<MergeCheck>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrDashboardItem {
    pub pr: PullRequest,
    pub latest_triage: Option<TriageRun>,
    pub needs_retriage: bool,
    pub collision_count: usize,
    pub gates_total: usize,
    pub gates_passed: usize,
    pub gates_required: usize,
    pub merge_preflight: MergePreflight,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrDetailResponse {
    pub pr: PullRequest,
    pub latest_triage: Option<TriageRun>,
    pub triage_history: Vec<TriageRun>,
    pub needs_retriage: bool,
    pub relationships: Vec<PrRelationship>,
    pub related_prs: Vec<PullRequest>,
    pub validation_gates: Vec<ValidationGate>,
    pub reply_drafts: Vec<ReplyDraft>,
    pub merge_preflight: MergePreflight,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TriageProgressEvent {
    pub job_id: String,
    pub pr_id: String,
    pub pr_number: i64,
    pub stage: String, // "queued" | "scanning" | "running_ai" | "saving" | "completed" | "failed"
    pub message: String,
    pub progress_pct: u8,
}
