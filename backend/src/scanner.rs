use regex::Regex;
use std::sync::OnceLock;

use crate::models::{PullRequest, StaticFlag};

fn is_test_path(path: &str) -> bool {
    let lower = path.to_lowercase();
    lower.contains("test")
        || lower.starts_with("tests/")
        || lower.contains("/tests/")
        || lower.ends_with("_spec.rs")
        || lower.ends_with("_test.py")
}

fn is_bio_coord_path(path: &str) -> bool {
    let lower = path.to_lowercase();
    [
        "bed", "gtf", "gff", "vcf", "sam", "bam", "cigar", "coord", "interval", "exon", "strand",
        "align", "genome", "annot", "region", "locus",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

/// Deterministic zero-token scientific & bioinformatics pre-pass scanner.
pub fn scan_pr(pr: &PullRequest) -> Vec<StaticFlag> {
    let mut flags = Vec::new();

    static TOL_RE: OnceLock<Regex> = OnceLock::new();
    let tol_re = TOL_RE.get_or_init(|| {
        Regex::new(r"(?i)\b(rtol|atol|abs_tol|rel_tol|epsilon|tol)\s*[:=]\s*([0-9]+(?:\.[0-9]+)?(?:e[+-]?[0-9]+)?)")
            .unwrap()
    });

    static SKIP_RE: OnceLock<Regex> = OnceLock::new();
    let skip_re = SKIP_RE.get_or_init(|| {
        Regex::new(r"(?i)(#\[ignore\]|pytest\.mark\.(skip|xfail)|@unittest\.skip|@pytest\.mark\.skip)")
            .unwrap()
    });

    static COORD_RE: OnceLock<Regex> = OnceLock::new();
    let coord_re = COORD_RE.get_or_init(|| {
        Regex::new(r"(?i)\b(start|end|pos|offset|exon_start|exon_end|bed_start|gtf_start)\b.*([+-]\s*1|\.\.=|\.\.)")
            .unwrap()
    });

    static DEFAULT_PARAM_RE: OnceLock<Regex> = OnceLock::new();
    let default_param_re = DEFAULT_PARAM_RE.get_or_init(|| {
        Regex::new(r"(?i)\b(default_value|default|kmer_size|k_size|phred|mapq|fdr|alpha|p_val|min_qual|gap_open|gap_extend|seed|minimizer_w)\b\s*[:=]\s*([A-Za-z0-9_.\-]+)")
            .unwrap()
    });

    static SPEEDUP_CLAIM_RE: OnceLock<Regex> = OnceLock::new();
    let speedup_claim_re = SPEEDUP_CLAIM_RE.get_or_init(|| {
        Regex::new(r"(?i)(\d+(?:\.\d+)?\s*[x×]\s*(faster|speedup)|significant(ly)?\s+faster|\d+%\s*(faster|less memory|reduction))")
            .unwrap()
    });

    static AI_BOILERPLATE_RE: OnceLock<Regex> = OnceLock::new();
    let ai_boilerplate_re = AI_BOILERPLATE_RE.get_or_init(|| {
        Regex::new(r"(?i)(##\s*summary of changes|this pull request comprehensively|key highlights:|delves into|robust and seamless|generated (with|by) (claude|gpt|copilot|codex|cursor|aider))")
            .unwrap()
    });

    static AI_DISCLOSURE_RE: OnceLock<Regex> = OnceLock::new();
    let ai_disclosure_re = AI_DISCLOSURE_RE.get_or_init(|| {
        Regex::new(r"(?i)(ai disclosure|ai-assisted|assisted by|used (claude|codex|copilot|chatgpt|gemini|llm))")
            .unwrap()
    });

    let has_added_tests = pr.files.iter().any(|f| is_test_path(&f.path) && f.additions > 0);

    for file in &pr.files {
        let mut removed_tols: Vec<(String, f64)> = Vec::new();
        let mut added_tols: Vec<(String, f64)> = Vec::new();
        let mut removed_asserts = 0usize;
        let mut added_asserts = 0usize;
        let mut added_skips = 0usize;
        let mut coord_edits = 0usize;
        let mut changed_defaults: Vec<(String, String, String)> = Vec::new();
        let mut removed_defaults: Vec<(String, String)> = Vec::new();

        for line in file.patch.lines() {
            if line.starts_with("---") || line.starts_with("+++") || line.starts_with("@@") {
                continue;
            }
            if let Some(rest) = line.strip_prefix('-') {
                for cap in tol_re.captures_iter(rest) {
                    if let Ok(v) = cap[2].parse::<f64>() {
                        removed_tols.push((cap[1].to_lowercase(), v));
                    }
                }
                if rest.contains("assert") {
                    removed_asserts += 1;
                }
                for cap in default_param_re.captures_iter(rest) {
                    removed_defaults.push((cap[1].to_lowercase(), cap[2].to_string()));
                }
            } else if let Some(rest) = line.strip_prefix('+') {
                for cap in tol_re.captures_iter(rest) {
                    if let Ok(v) = cap[2].parse::<f64>() {
                        added_tols.push((cap[1].to_lowercase(), v));
                    }
                }
                if rest.contains("assert") {
                    added_asserts += 1;
                }
                if skip_re.is_match(rest) {
                    added_skips += 1;
                }
                if coord_re.is_match(rest) {
                    coord_edits += 1;
                }
                for cap in default_param_re.captures_iter(rest) {
                    let key = cap[1].to_lowercase();
                    let new_val = cap[2].to_string();
                    if let Some((_, old_val)) = removed_defaults.iter().find(|(k, _)| *k == key)
                        && *old_val != new_val
                    {
                        changed_defaults.push((key, old_val.clone(), new_val));
                    }
                }
            }
        }

        // 1. Tolerance weakening check
        for (key, new_v) in &added_tols {
            if let Some((_, old_v)) = removed_tols.iter().find(|(k, _)| k == key)
                && *new_v > *old_v * 1.5
            {
                flags.push(StaticFlag {
                    code: "TOLERANCE_RELAXED".into(),
                    title: format!("Numerical tolerance `{key}` relaxed ({old_v:e} → {new_v:e})"),
                    severity: "blocker".into(),
                    category: "tolerance_weakening".into(),
                    file: Some(file.path.clone()),
                    line: None,
                    evidence: format!(
                        "`{}` widened `{key}` from `{old_v}` to `{new_v}` without verified mathematical justification.",
                        file.path
                    ),
                    rule_hint: Some("sci/tolerance-integrity".into()),
                });
            }
        }

        // 2. Deleted assertions or skipped tests
        if is_test_path(&file.path) && removed_asserts > added_asserts && removed_asserts >= 1 {
            flags.push(StaticFlag {
                code: "ASSERTIONS_REMOVED".into(),
                title: format!(
                    "Test assertions reduced ({removed_asserts} removed vs {added_asserts} added)"
                ),
                severity: "blocker".into(),
                category: "tolerance_weakening".into(),
                file: Some(file.path.clone()),
                line: None,
                evidence: format!(
                    "Net reduction in assertions inside test file `{}`.",
                    file.path
                ),
                rule_hint: Some("sci/tolerance-integrity".into()),
            });
        }

        if is_test_path(&file.path) && added_skips > 0 {
            flags.push(StaticFlag {
                code: "TEST_SKIPPED".into(),
                title: format!("Added {added_skips} test skip/ignore attribute(s)"),
                severity: "blocker".into(),
                category: "tolerance_weakening".into(),
                file: Some(file.path.clone()),
                line: None,
                evidence: format!(
                    "Diff introduces skip/xfail/#[ignore] in `{}`.",
                    file.path
                ),
                rule_hint: Some("sci/tolerance-integrity".into()),
            });
        }

        // 3. Bioinformatics coordinate & indexing hazard
        if !is_test_path(&file.path) && (coord_edits > 0 || is_bio_coord_path(&file.path)) {
            if coord_edits > 0 && !has_added_tests {
                flags.push(StaticFlag {
                    code: "BIO_COORD_UNTESTED".into(),
                    title: "Genomic coordinate arithmetic modified without boundary tests".into(),
                    severity: "blocker".into(),
                    category: "coordinate_hazard".into(),
                    file: Some(file.path.clone()),
                    line: None,
                    evidence: format!(
                        "Found {coord_edits} interval/coordinate offset edit(s) in `{}` with no corresponding test additions.",
                        file.path
                    ),
                    rule_hint: Some("bio/coordinate-bounds".into()),
                });
            } else if coord_edits > 0 {
                flags.push(StaticFlag {
                    code: "BIO_COORD_TOUCHED".into(),
                    title: "Genomic coordinate arithmetic touched (verify 0/1-based bounds)".into(),
                    severity: "info".into(),
                    category: "coordinate_hazard".into(),
                    file: Some(file.path.clone()),
                    line: None,
                    evidence: format!(
                        "Found {coord_edits} coordinate offset edit(s) in `{}` (tests were modified—verify single-base & strand edge cases).",
                        file.path
                    ),
                    rule_hint: Some("bio/coordinate-bounds".into()),
                });
            }
        }

        // 4. Silent default parameter / scientific constant shift
        for (param, old_v, new_v) in changed_defaults {
            let mentioned = pr.body.to_lowercase().contains(&param)
                || pr.title.to_lowercase().contains(&param);
            flags.push(StaticFlag {
                code: if mentioned {
                    "DEFAULT_PARAM_CHANGED".into()
                } else {
                    "SILENT_DEFAULT_SHIFT".into()
                },
                title: format!("Default `{param}` changed ({old_v} → {new_v})"),
                severity: if mentioned { "warn" } else { "blocker" }.into(),
                category: "silent_default".into(),
                file: Some(file.path.clone()),
                line: None,
                evidence: if mentioned {
                    format!(
                        "`{}` changes default `{param}` from `{old_v}` to `{new_v}` (mentioned in PR; verify validation benchmark).",
                        file.path
                    )
                } else {
                    format!(
                        "`{}` silently alters default `{param}` from `{old_v}` to `{new_v}` without mentioning `{param}` in the PR description.",
                        file.path
                    )
                },
                rule_hint: Some("bio/phred-and-stat-defaults".into()),
            });
        }
    }

    // 5. Claim-vs-diff benchmark check
    if speedup_claim_re.is_match(&pr.body) || speedup_claim_re.is_match(&pr.title) {
        let has_bench_evidence = pr.body.to_lowercase().contains("benchmark")
            && (pr.body.contains("ms")
                || pr.body.contains("sec")
                || pr.body.contains("rss")
                || pr.body.contains("zenodo")
                || pr.body.contains("chr"));
        if !has_bench_evidence {
            flags.push(StaticFlag {
                code: "UNSUBSTANTIATED_PERF_CLAIM".into(),
                title: "Performance/speedup claim lacks concrete benchmark numbers".into(),
                severity: "warn".into(),
                category: "claim_mismatch".into(),
                file: None,
                line: None,
                evidence: "PR claims a quantitative speedup or memory gain without reproducible dataset/timing measurements.".into(),
                rule_hint: Some("sci/claim-vs-diff".into()),
            });
        }
    }

    // 6. Scope sprawl & issue-first
    let total_loc = pr.additions + pr.deletions;
    if total_loc > 300 && pr.linked_issues.is_empty() {
        flags.push(StaticFlag {
            code: "LARGE_PR_NO_ISSUE".into(),
            title: format!("Large PR ({total_loc} LOC) has no linked issue"),
            severity: "warn".into(),
            category: "scope_sprawl".into(),
            file: None,
            line: None,
            evidence: format!(
                "Changes {} files (+{}/-{}) without referencing an existing GitHub issue.",
                pr.changed_files_count, pr.additions, pr.deletions
            ),
            rule_hint: Some("sci/issue-first-large-pr".into()),
        });
    }

    if pr.changed_files_count >= 12 {
        flags.push(StaticFlag {
            code: "FILE_SPRAWL".into(),
            title: format!("Wide blast radius ({} files touched)", pr.changed_files_count),
            severity: "warn".into(),
            category: "scope_sprawl".into(),
            file: None,
            line: None,
            evidence: "Large multi-module diffs increase review load and merge conflict risk.".into(),
            rule_hint: Some("sci/issue-first-large-pr".into()),
        });
    }

    // 7. AI boilerplate / disclosure heuristic
    if ai_boilerplate_re.is_match(&pr.body) && !ai_disclosure_re.is_match(&pr.body) {
        flags.push(StaticFlag {
            code: "SUSPECTED_UNDISCLOSED_AI".into(),
            title: "AI-style PR boilerplate without explicit AI disclosure".into(),
            severity: "warn".into(),
            category: "ai_disclosure".into(),
            file: None,
            line: None,
            evidence: "PR description contains common LLM summary phrasing without an AI disclosure statement.".into(),
            rule_hint: Some("sci/ai-disclosure".into()),
        });
    }

    flags
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::PrFileDiff;

    #[test]
    fn flags_relaxed_tolerance_and_deleted_assertions() {
        let pr = PullRequest {
            id: "pr-1".into(),
            repo_id: "repo-1".into(),
            number: 99,
            title: "Fix flaky quant test".into(),
            body: "Makes CI pass.".into(),
            author: "bot-user".into(),
            author_association: "FIRST_TIME_CONTRIBUTOR".into(),
            author_merged_prs: 0,
            state: "open".into(),
            is_draft: false,
            head_sha: "abc".into(),
            head_ref: "fix-test".into(),
            base_branch: "main".into(),
            ci_status: "passing".into(),
            additions: 2,
            deletions: 4,
            changed_files_count: 1,
            files: vec![PrFileDiff {
                path: "tests/test_quant.py".into(),
                status: "modified".into(),
                additions: 2,
                deletions: 4,
                patch: "@@ -10,5 +10,3 @@\n-assert np.allclose(a, b, rtol=1e-6)\n-assert len(outliers) == 0\n+assert np.allclose(a, b, rtol=1e-2)\n".into(),
            }],
            linked_issues: vec![],
            labels: vec![],
            commits_count: 1,
            comments_count: 0,
            html_url: "".into(),
            static_flags: vec![],
            created_at: "".into(),
            updated_at: "".into(),
        };

        let flags = scan_pr(&pr);
        assert!(flags.iter().any(|f| f.code == "TOLERANCE_RELAXED"));
        assert!(flags.iter().any(|f| f.code == "ASSERTIONS_REMOVED"));
    }
}
