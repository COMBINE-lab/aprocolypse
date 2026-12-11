use std::collections::{HashMap, HashSet};

use crate::models::{CollisionCluster, PrRelationship, PullRequest, TriageRun};

fn tokenize(text: &str) -> HashSet<String> {
    const STOP: &[&str] = &[
        "the", "and", "for", "with", "from", "that", "this", "into", "when", "fix", "add",
        "update", "code", "file", "files", "change", "changes", "using", "make", "more", "some",
        "have", "been", "will", "should", "also", "only", "does", "not", "are", "was", "were",
    ];
    let stop: HashSet<&str> = STOP.iter().copied().collect();
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
        .map(|t| t.to_lowercase())
        .filter(|t| t.len() >= 3 && !stop.contains(t.as_str()))
        .collect()
}

fn jaccard(a: &HashSet<String>, b: &HashSet<String>) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let inter = a.intersection(b).count() as f64;
    let union = a.union(b).count() as f64;
    if union == 0.0 { 0.0 } else { inter / union }
}

/// Computes pairwise PR relationships: `same_issue`, `file_collision`, and `duplicate_intent`.
pub fn compute_relationships(repo_id: &str, prs: &[PullRequest]) -> Vec<PrRelationship> {
    let open_prs: Vec<&PullRequest> = prs.iter().filter(|p| p.state == "open").collect();
    let now = chrono::Utc::now().to_rfc3339();
    let mut rels = Vec::new();

    let file_sets: Vec<HashSet<String>> = open_prs
        .iter()
        .map(|pr| pr.files.iter().map(|f| f.path.clone()).collect())
        .collect();
    let token_sets: Vec<HashSet<String>> = open_prs
        .iter()
        .map(|pr| tokenize(&format!("{} {}", pr.title, pr.body)))
        .collect();

    for i in 0..open_prs.len() {
        for j in (i + 1)..open_prs.len() {
            let a = open_prs[i];
            let b = open_prs[j];

            let shared_issues: Vec<i64> = a
                .linked_issues
                .iter()
                .filter(|iss| b.linked_issues.contains(iss))
                .copied()
                .collect();

            let mut shared_files: Vec<String> = file_sets[i]
                .intersection(&file_sets[j])
                .cloned()
                .collect();
            shared_files.sort();

            let file_jaccard = jaccard(&file_sets[i], &file_sets[j]);
            let text_sim = jaccard(&token_sets[i], &token_sets[j]);

            if !shared_issues.is_empty() {
                let issue_str = shared_issues
                    .iter()
                    .map(|n| format!("#{n}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                rels.push(PrRelationship {
                    id: uuid::Uuid::new_v4().to_string(),
                    repo_id: repo_id.into(),
                    source_pr_id: a.id.clone(),
                    target_pr_id: b.id.clone(),
                    kind: "same_issue".into(),
                    score: (0.85 + 0.15 * file_jaccard).min(1.0),
                    shared_files: shared_files.clone(),
                    shared_issues: shared_issues.clone(),
                    explanation: format!(
                        "Both PR #{} and PR #{} target issue {} ({} overlapping file(s)).",
                        a.number,
                        b.number,
                        issue_str,
                        shared_files.len()
                    ),
                    created_at: now.clone(),
                });
            } else if !shared_files.is_empty() && (text_sim >= 0.22 || file_jaccard >= 0.45) {
                rels.push(PrRelationship {
                    id: uuid::Uuid::new_v4().to_string(),
                    repo_id: repo_id.into(),
                    source_pr_id: a.id.clone(),
                    target_pr_id: b.id.clone(),
                    kind: "duplicate_intent".into(),
                    score: (0.55 * file_jaccard + 0.45 * text_sim).clamp(0.45, 0.96),
                    shared_files: shared_files.clone(),
                    shared_issues: vec![],
                    explanation: format!(
                        "High overlap between PR #{} and PR #{}: {} shared file(s) and similar problem description.",
                        a.number,
                        b.number,
                        shared_files.len()
                    ),
                    created_at: now.clone(),
                });
            } else if !shared_files.is_empty() {
                rels.push(PrRelationship {
                    id: uuid::Uuid::new_v4().to_string(),
                    repo_id: repo_id.into(),
                    source_pr_id: a.id.clone(),
                    target_pr_id: b.id.clone(),
                    kind: "file_collision".into(),
                    score: (0.35 + 0.55 * file_jaccard).clamp(0.35, 0.90),
                    shared_files: shared_files.clone(),
                    shared_issues: vec![],
                    explanation: format!(
                        "Merge-conflict radar: PR #{} and PR #{} both modify {}.",
                        a.number,
                        b.number,
                        shared_files.join(", ")
                    ),
                    created_at: now.clone(),
                });
            }
        }
    }

    rels.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    rels
}

/// Groups connected PRs into actionable Collision Clusters with a recommended winner.
pub fn build_clusters(
    prs: &[PullRequest],
    rels: &[PrRelationship],
    latest_triages: &HashMap<String, TriageRun>,
) -> Vec<CollisionCluster> {
    let pr_by_id: HashMap<&str, &PullRequest> = prs.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut adj: HashMap<&str, Vec<&PrRelationship>> = HashMap::new();
    for rel in rels {
        adj.entry(rel.source_pr_id.as_str()).or_default().push(rel);
        adj.entry(rel.target_pr_id.as_str()).or_default().push(rel);
    }

    let mut visited: HashSet<&str> = HashSet::new();
    let mut clusters = Vec::new();
    let mut idx = 1usize;

    for pr in prs {
        if !adj.contains_key(pr.id.as_str()) || visited.contains(pr.id.as_str()) {
            continue;
        }
        // BFS connected component
        let mut stack = vec![pr.id.as_str()];
        let mut members: Vec<String> = Vec::new();
        let mut cluster_files: HashSet<String> = HashSet::new();
        let mut cluster_issues: HashSet<i64> = HashSet::new();
        let mut has_same_issue = false;
        let mut has_dup = false;

        while let Some(curr) = stack.pop() {
            if !visited.insert(curr) {
                continue;
            }
            members.push(curr.to_string());
            if let Some(edges) = adj.get(curr) {
                for e in edges {
                    if e.kind == "same_issue" {
                        has_same_issue = true;
                    } else if e.kind == "duplicate_intent" {
                        has_dup = true;
                    }
                    for f in &e.shared_files {
                        cluster_files.insert(f.clone());
                    }
                    for iss in &e.shared_issues {
                        cluster_issues.insert(*iss);
                    }
                    let next = if e.source_pr_id == curr {
                        e.target_pr_id.as_str()
                    } else {
                        e.source_pr_id.as_str()
                    };
                    if !visited.contains(next) {
                        stack.push(next);
                    }
                }
            }
        }

        members.sort_by_key(|id| pr_by_id.get(id.as_str()).map(|p| p.number).unwrap_or(0));

        // Score each member to recommend a preferred PR (lowest risk, passing CI, fewer blockers, smaller clean diff)
        let mut best_id: Option<String> = None;
        let mut best_score = i64::MIN;
        let mut best_reason = String::new();

        for id in &members {
            if let Some(p) = pr_by_id.get(id.as_str()) {
                let mut score: i64 = 100;
                if p.ci_status == "passing" {
                    score += 35;
                } else if p.ci_status == "failing" {
                    score -= 40;
                }
                let blockers = p
                    .static_flags
                    .iter()
                    .filter(|f| f.severity == "blocker")
                    .count() as i64;
                score -= blockers * 35;
                let loc = p.additions + p.deletions;
                score -= (loc / 40).min(40);
                if let Some(t) = latest_triages.get(id) {
                    score -= t.risk_score / 2;
                }
                if p.files.iter().any(|f| f.path.to_lowercase().contains("test")) {
                    score += 20;
                }
                if score > best_score {
                    best_score = score;
                    best_id = Some(id.clone());
                    best_reason = format!(
                        "PR #{} has {} CI, {} static blocker(s), and a focused {}-line diff.",
                        p.number,
                        p.ci_status,
                        blockers,
                        loc
                    );
                }
            }
        }

        let mut sorted_files: Vec<String> = cluster_files.into_iter().collect();
        sorted_files.sort();
        let mut sorted_issues: Vec<i64> = cluster_issues.into_iter().collect();
        sorted_issues.sort();

        let (label, primary_reason) = if has_same_issue && !sorted_issues.is_empty() {
            (
                format!(
                    "Competing Fixes for Issue {}",
                    sorted_issues
                        .iter()
                        .map(|i| format!("#{i}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                "same_issue".into(),
            )
        } else if has_dup {
            (
                format!(
                    "Overlapping Intent ({})",
                    sorted_files
                        .first()
                        .cloned()
                        .unwrap_or_else(|| format!("Cluster {idx}"))
                ),
                "duplicate_intent".into(),
            )
        } else {
            (
                format!(
                    "File Hotspot ({})",
                    sorted_files
                        .first()
                        .cloned()
                        .unwrap_or_else(|| format!("Cluster {idx}"))
                ),
                "file_collision".into(),
            )
        };

        clusters.push(CollisionCluster {
            id: format!("cluster-{idx}"),
            label,
            primary_reason,
            pr_ids: members,
            shared_files: sorted_files,
            shared_issues: sorted_issues,
            recommended_pr_id: best_id,
            recommendation_reason: best_reason,
        });
        idx += 1;
    }

    clusters
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AuthorProvenance, PrFileDiff};

    fn mk_pr(id: &str, num: i64, title: &str, issues: Vec<i64>, files: Vec<&str>) -> PullRequest {
        PullRequest {
            id: id.into(),
            repo_id: "r1".into(),
            number: num,
            title: title.into(),
            body: "".into(),
            author: "alice".into(),
            author_association: "CONTRIBUTOR".into(),
            author_merged_prs: 2,
            author_provenance: AuthorProvenance::default(),
            state: "open".into(),
            is_draft: false,
            head_sha: "sha".into(),
            head_ref: "b".into(),
            base_branch: "main".into(),
            ci_status: "passing".into(),
            additions: 10,
            deletions: 2,
            changed_files_count: files.len() as i64,
            files: files
                .into_iter()
                .map(|p| PrFileDiff {
                    path: p.into(),
                    status: "modified".into(),
                    additions: 10,
                    deletions: 2,
                    patch: "".into(),
                })
                .collect(),
            linked_issues: issues,
            labels: vec![],
            commits_count: 1,
            comments_count: 0,
            comments: vec![],
            html_url: "".into(),
            static_flags: vec![],
            github_check_status: None,
            github_check_url: None,
            synced_labels: vec![],
            created_at: "".into(),
            updated_at: "".into(),
        }
    }

    #[test]
    fn links_competing_prs_for_same_issue() {
        let prs = vec![
            mk_pr("a", 1, "Fix reverse strand GTF bug", vec![142], vec!["src/gtf.rs"]),
            mk_pr("b", 2, "GTF reverse strand fix", vec![142], vec!["src/gtf.rs", "src/cigar.rs"]),
        ];
        let rels = compute_relationships("r1", &prs);
        assert_eq!(rels.len(), 1);
        assert_eq!(rels[0].kind, "same_issue");
        assert_eq!(rels[0].shared_issues, vec![142]);
    }
}
