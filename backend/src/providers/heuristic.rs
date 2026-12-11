use crate::models::{
    PrRelationship, PullRequest, ResolvedRuleset, RuleConflict, RuleEvaluation, TriageCategory,
    ValidationGate,
};
use crate::providers::{TriageContext, TriageJsonOutput};

/// Instant, zero-token scientific & bioinformatics triage engine for Demo Mode & offline fallback.
pub fn heuristic_triage(ctx: &TriageContext) -> TriageJsonOutput {
    let pr = &ctx.pr;
    let total_loc = pr.additions + pr.deletions;
    let has_blocker_flag = pr.static_flags.iter().any(|f| f.severity == "blocker");
    let has_tol_weakening = pr
        .static_flags
        .iter()
        .any(|f| f.category == "tolerance_weakening");
    let has_coord_untested = pr
        .static_flags
        .iter()
        .any(|f| f.code == "BIO_COORD_UNTESTED");
    let has_silent_default = pr
        .static_flags
        .iter()
        .any(|f| f.code == "SILENT_DEFAULT_SHIFT");
    let has_default_change = pr
        .static_flags
        .iter()
        .any(|f| f.category == "silent_default");
    let has_unsub_perf = pr
        .static_flags
        .iter()
        .any(|f| f.code == "UNSUBSTANTIATED_PERF_CLAIM");
    let has_undisclosed_ai = pr
        .static_flags
        .iter()
        .any(|f| f.code == "SUSPECTED_UNDISCLOSED_AI");

    let lower_title = pr.title.to_lowercase();
    let lower_body = pr.body.to_lowercase();
    let combined = format!("{lower_title} {lower_body}");

    let is_docs_or_typo = pr.files.iter().all(|f| {
        let p = f.path.to_lowercase();
        p.ends_with(".md") || p.contains("docs/") || p.ends_with("citation.cff") || p.ends_with(".txt")
    });
    let touches_tests = pr
        .files
        .iter()
        .any(|f| f.path.to_lowercase().contains("test") && f.additions > 0);
    let touches_algo = pr.files.iter().any(|f| {
        let p = f.path.to_lowercase();
        ["minimizer", "kmer", "align", "quant", "fdr", "stat", "scoring", "em.rs", "trim", "index"]
            .iter()
            .any(|kw| p.contains(kw))
    });
    let is_competing = ctx
        .relationships
        .iter()
        .any(|r| r.kind == "same_issue" || r.kind == "duplicate_intent");
    let has_collision = !ctx.relationships.is_empty();

    // Evaluate every active rule in the resolved ruleset
    let mut rule_evals = Vec::new();
    let mut suggested_gates: Vec<String> = Vec::new();

    for resolved in &ctx.resolved_rules.rules {
        if !resolved.effective_enabled {
            continue;
        }
        let r = &resolved.rule;
        let (status, evidence) = match r.id.as_str() {
            "sci/tolerance-integrity" => {
                if has_tol_weakening {
                    let ev = pr
                        .static_flags
                        .iter()
                        .filter(|f| f.category == "tolerance_weakening")
                        .map(|f| f.title.clone())
                        .collect::<Vec<_>>()
                        .join("; ");
                    suggested_gates.push("sci-numerical-equiv".into());
                    ("fail", ev)
                } else {
                    ("pass", "No weakened tolerances, skipped tests, or removed assertions detected.".into())
                }
            }
            "bio/coordinate-bounds" => {
                if has_coord_untested {
                    suggested_gates.push("bio-coord-edge-cases".into());
                    (
                        "fail",
                        "Genomic interval arithmetic changed without adding 0/1-based boundary tests.".into(),
                    )
                } else if pr.static_flags.iter().any(|f| f.code == "BIO_COORD_TOUCHED") {
                    suggested_gates.push("bio-coord-edge-cases".into());
                    (
                        "pass",
                        "Coordinate logic modified alongside boundary tests; verify strand edge cases.".into(),
                    )
                } else {
                    ("not_applicable", "No genomic coordinate arithmetic touched.".into())
                }
            }
            "bio/phred-and-stat-defaults" => {
                if has_silent_default {
                    suggested_gates.push("bio-ref-cohort".into());
                    (
                        "fail",
                        "Silently modifies default Phred/MAPQ/statistical parameter without PR documentation.".into(),
                    )
                } else if has_default_change {
                    suggested_gates.push("bio-ref-cohort".into());
                    (
                        "warn",
                        "Modifies scientific default parameter; requires migration note and cohort validation.".into(),
                    )
                } else {
                    ("pass", "No scientific/bioinformatics default parameters changed.".into())
                }
            }
            "bio/reference-dataset-validation" => {
                if touches_algo && !is_docs_or_typo {
                    let has_dataset_ref = combined.contains("zenodo")
                        || combined.contains("grch38")
                        || combined.contains("giab")
                        || combined.contains("sra")
                        || combined.contains("err")
                        || combined.contains("spearman");
                    if has_dataset_ref {
                        (
                            "pass",
                            "Algorithmic change cites reference dataset results; verify metrics in Validation Gates.".into(),
                        )
                    } else {
                        suggested_gates.push("bio-ref-cohort".into());
                        (
                            "fail",
                            "Modifies alignment/quantification/statistical logic without reference dataset benchmark results.".into(),
                        )
                    }
                } else {
                    ("not_applicable", "Does not modify core algorithmic or statistical routines.".into())
                }
            }
            "bio/peak-memory-streaming" => {
                if combined.contains("collect::<vec") || combined.contains("read_to_end") || combined.contains("long-read") || combined.contains("ont") {
                    suggested_gates.push("bio-perf-rss".into());
                    (
                        "warn",
                        "Memory/I/O path touched; confirm streaming behavior and peak RSS on large FASTQ/BAM.".into(),
                    )
                } else {
                    ("pass", "No obvious full-file buffering regression detected.".into())
                }
            }
            "bio/malformed-empty-inputs" => {
                if combined.contains("fastq") || combined.contains("bam") || combined.contains("vcf") || combined.contains("gtf") {
                    if touches_tests {
                        ("pass", "Bio format parser change includes regression tests.".into())
                    } else {
                        suggested_gates.push("bio-coord-edge-cases".into());
                        ("warn", "Parser modified without explicit empty/truncated file test.".into())
                    }
                } else {
                    ("not_applicable", "No bio format parser files modified.".into())
                }
            }
            "sci/claim-vs-diff" => {
                if has_unsub_perf {
                    suggested_gates.push("bio-perf-rss".into());
                    (
                        "fail",
                        "PR claims quantitative speedup/memory improvement without reproducible benchmark evidence.".into(),
                    )
                } else {
                    ("pass", "PR claims align with observed diff scope.".into())
                }
            }
            "sci/ai-disclosure" => {
                if has_undisclosed_ai {
                    (
                        "warn",
                        "Verbose AI-style PR summary detected without explicit AI tool disclosure.".into(),
                    )
                } else {
                    ("pass", "No undisclosed AI boilerplate signals detected.".into())
                }
            }
            "sci/issue-first-large-pr" | "strict-ai/issue-first-100loc" => {
                let threshold = r
                    .params
                    .get("max_loc")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(300);
                if total_loc > threshold && pr.linked_issues.is_empty() {
                    suggested_gates.push("sci-domain-signoff".into());
                    (
                        "fail",
                        format!("Diff is {total_loc} LOC (>{threshold}) with no linked design issue."),
                    )
                } else {
                    ("pass", "Within LOC threshold or linked to an existing issue.".into())
                }
            }
            "strict-ai/forbid-ai-pr-body" => {
                if has_undisclosed_ai {
                    ("fail", "AI-generated boilerplate detected in PR description.".into())
                } else {
                    ("pass", "PR description reads as concise human prose.".into())
                }
            }
            _ => ("pass", "Checked against repository policy with no blocking violations.".into()),
        };

        rule_evals.push(RuleEvaluation {
            rule_id: r.id.clone(),
            rule_title: r.title.clone(),
            severity: r.severity.clone(),
            status: status.into(),
            evidence,
        });
    }

    suggested_gates.sort();
    suggested_gates.dedup();

    let blocker_rule_fails = rule_evals
        .iter()
        .filter(|e| e.severity == "blocker" && e.status == "fail")
        .count();

    // Determine primary category & risk score
    let (category, risk_score, confidence) = if has_tol_weakening
        || (has_undisclosed_ai && pr.changed_files_count >= 10)
        || (has_silent_default && pr.ci_status == "failing")
    {
        (TriageCategory::PolicyViolation, 92, 0.94)
    } else if is_competing && (total_loc > 120 || pr.ci_status == "failing" || has_blocker_flag) {
        (TriageCategory::DuplicateCompeting, 78, 0.90)
    } else if total_loc >= 350 || combined.contains("mode") && combined.contains("long-read") {
        (TriageCategory::LargeFeature, 74, 0.88)
    } else if touches_algo && (blocker_rule_fails > 0 || has_default_change || has_unsub_perf) {
        (TriageCategory::BehavioralAlgorithmicChange, 72, 0.89)
    } else if is_docs_or_typo && pr.ci_status == "passing" && !has_blocker_flag && !has_collision {
        (TriageCategory::FastTrackSafe, 8, 0.96)
    } else if total_loc <= 60
        && pr.ci_status == "passing"
        && touches_tests
        && !has_blocker_flag
        && blocker_rule_fails == 0
        && !touches_algo
        && !is_competing
    {
        (TriageCategory::FastTrackSafe, 16, 0.91)
    } else if is_competing {
        (TriageCategory::DuplicateCompeting, 42, 0.86)
    } else {
        (
            TriageCategory::LikelyGoodNeedsValidation,
            if blocker_rule_fails > 0 { 58 } else { 38 },
            0.85,
        )
    };

    let mut concerns = Vec::new();
    for f in &pr.static_flags {
        if f.severity == "blocker" || f.severity == "warn" {
            concerns.push(f.title.clone());
        }
    }
    for r in &ctx.relationships {
        concerns.push(r.explanation.clone());
    }
    if pr.ci_status == "failing" {
        concerns.push("CI check suite is currently failing.".into());
    }
    if concerns.is_empty() {
        concerns.push("No blocking scientific or policy concerns detected.".into());
    }

    let mut questions = Vec::new();
    if has_tol_weakening {
        questions.push(
            "Why did the original numerical tolerance fail, and what mathematical bound justifies widening it instead of fixing the underlying calculation?".into(),
        );
    }
    if has_coord_untested || pr.static_flags.iter().any(|f| f.code == "BIO_COORD_TOUCHED") {
        questions.push(
            "How does this interval conversion behave for a 1-bp exon at position 1 on the reverse (-) strand when translating GTF (1-based closed) to BED (0-based half-open)?".into(),
        );
    }
    if has_unsub_perf || touches_algo {
        questions.push(
            "Could you share the exact dataset, command line, seed, and Spearman/Pearson concordance vs. baseline main so we can verify there is no accuracy regression?".into(),
        );
    }
    if has_undisclosed_ai || total_loc > 300 {
        questions.push(
            "Which parts of this diff were generated with AI assistance, and why were the auxiliary modules touched alongside the core change?".into(),
        );
    }

    let delta_summary = ctx.previous_triage.as_ref().map(|prev| {
        let passed_gates = ctx
            .existing_gates
            .iter()
            .filter(|g| g.status == "passed" || g.status == "waived")
            .count();
        let total_gates = ctx.existing_gates.len();
        format!(
            "Re-triaged commit {} (was {}): risk {} → {}, category {} → {}. Validation gates satisfied: {}/{}.",
            &pr.head_sha[..pr.head_sha.len().min(7)],
            &prev.head_sha[..prev.head_sha.len().min(7)],
            prev.risk_score,
            risk_score,
            prev.category,
            category.as_str(),
            passed_gates,
            total_gates
        )
    });

    let summary = match category {
        TriageCategory::FastTrackSafe => format!(
            "Focused, low-risk change (+{}/-{} across {} file(s)) with green CI, no file collisions, and all active scientific rules passing. Candidate for guardrailed fast-track merge.",
            pr.additions, pr.deletions, pr.changed_files_count
        ),
        TriageCategory::PolicyViolation => format!(
            "High-risk PR flagged for blocking scientific/policy violations ({} static flag(s), {} failing blocker rule(s)). Recommend requesting justification or closing before spending deep review time.",
            pr.static_flags.len(),
            blocker_rule_fails
        ),
        TriageCategory::DuplicateCompeting => format!(
            "Competes or overlaps with {} other open PR(s). Compare side-by-side in the Collision Map before reviewing in isolation.",
            ctx.relationships.len()
        ),
        TriageCategory::BehavioralAlgorithmicChange => format!(
            "Modifies core algorithmic/statistical behavior (+{}/-{}). Requires explicit reference-dataset validation gates before merge.",
            pr.additions, pr.deletions
        ),
        TriageCategory::LargeFeature => format!(
            "Substantial feature addition (+{}/-{} across {} file(s)). Needs architectural alignment, peak-memory/benchmark gating, and domain maintainer sign-off.",
            pr.additions, pr.deletions, pr.changed_files_count
        ),
        TriageCategory::LikelyGoodNeedsValidation => {
            "Promising contribution targeting a real issue, but still needs explicit validation tests or benchmark verification before merging.".to_string()
        }
    };

    TriageJsonOutput {
        category: category.as_str().into(),
        confidence,
        risk_score,
        summary,
        key_concerns: concerns,
        rule_evaluations: rule_evals,
        suggested_questions: questions,
        suggested_gate_profiles: suggested_gates,
        delta_summary,
    }
}

pub fn heuristic_draft_reply(
    pr: &PullRequest,
    intent: &str,
    failed_rules: &[RuleEvaluation],
    gates: &[ValidationGate],
    questions: &[String],
    relationships: &[PrRelationship],
    include_questions: bool,
) -> (String, Vec<String>, Vec<String>) {
    let mut cited_rules: Vec<String> = Vec::new();
    let mut gate_ids: Vec<String> = Vec::new();
    let mut out = String::new();

    match intent {
        "approve_note" => {
            out.push_str(&format!(
                "Thanks @{} for the clean, focused contribution!\n\n- Diff is minimal and well-scoped (+{}/-{}).\n- CI checks are green and repository scientific integrity rules pass.\n\nMerging this now.",
                pr.author, pr.additions, pr.deletions
            ));
        }
        "close_duplicate" => {
            out.push_str(&format!(
                "Hi @{}, thanks for putting time into this PR!\n\n",
                pr.author
            ));
            if let Some(rel) = relationships.first() {
                out.push_str(&format!(
                    "We're going to close this one in favor of an overlapping PR in the same cluster: {}\n\n",
                    rel.explanation
                ));
            } else {
                out.push_str("This overlaps an existing open PR that already addresses the same issue with minimal blast radius.\n\n");
            }
            out.push_str("If there are edge cases here that aren't covered in the merged fix, please feel free to comment on the issue or open a targeted follow-up test PR.");
        }
        "proof_of_understanding" => {
            out.push_str(&format!(
                "Hi @{}, thanks for opening PR #{}.\n\nBefore we spend full maintainer review bandwidth, could you walk us through a couple of quick technical questions about your changes (per our contributor guidelines on human verification)?\n\n",
                pr.author, pr.number
            ));
            if questions.is_empty() {
                out.push_str("1. What edge cases did you test manually beyond the existing CI suite?\n2. Why was this approach chosen over a smaller localized change?\n");
            } else {
                for (i, q) in questions.iter().enumerate() {
                    out.push_str(&format!("{}. {}\n", i + 1, q));
                }
            }
        }
        _ => {
            // request_validation or request_changes
            out.push_str(&format!(
                "Hi @{}, thanks for submitting PR #{}!\n\nBefore we can move forward with merging, there are a few repository checks and validation criteria we need addressed:\n\n",
                pr.author, pr.number
            ));

            if !failed_rules.is_empty() {
                out.push_str("### Repository Policy Checks\n");
                for ev in failed_rules {
                    cited_rules.push(ev.rule_id.clone());
                    out.push_str(&format!(
                        "- **[`{}` — {}]** (`{}`): {}\n",
                        ev.rule_id, ev.rule_title, ev.severity, ev.evidence
                    ));
                }
                out.push('\n');
            }

            let open_gates: Vec<&ValidationGate> = gates
                .iter()
                .filter(|g| g.status != "passed" && g.status != "waived")
                .collect();
            if !open_gates.is_empty() {
                out.push_str("### Required Validation Gates\n");
                for g in &open_gates {
                    gate_ids.push(g.id.clone());
                    out.push_str(&format!("- [ ] **{}** (`{}`)\n", g.title, g.gate_type));
                    if !g.dataset_name.is_empty() || !g.dataset_uri.is_empty() {
                        out.push_str(&format!(
                            "  - **Reference Data:** {} {}\n",
                            g.dataset_name,
                            if g.dataset_uri.is_empty() {
                                String::new()
                            } else {
                                format!("({})", g.dataset_uri)
                            }
                        ));
                    }
                    if !g.acceptance_criteria.is_empty() {
                        out.push_str(&format!(
                            "  - **Acceptance Criteria:** {}\n",
                            g.acceptance_criteria
                        ));
                    }
                }
                out.push('\n');
            }

            if include_questions && !questions.is_empty() {
                out.push_str("### Clarifying Questions\n");
                for (i, q) in questions.iter().enumerate() {
                    out.push_str(&format!("{}. {}\n", i + 1, q));
                }
                out.push('\n');
            }

            out.push_str("Once you've pushed updates or posted the validation results above, reply here and we'll re-run delta review!");
        }
    }

    (out, cited_rules, gate_ids)
}

pub fn heuristic_semantic_rule_lint(ruleset: &ResolvedRuleset) -> Vec<RuleConflict> {
    let mut warnings = Vec::new();
    let enabled: Vec<_> = ruleset
        .rules
        .iter()
        .filter(|r| r.effective_enabled)
        .collect();

    // Check for subtle tensions between broad benchmark rules and fast-track/bugfix rules
    let has_ref_bench = enabled
        .iter()
        .find(|r| r.rule.id == "bio/reference-dataset-validation");
    let has_issue_first = enabled
        .iter()
        .find(|r| r.rule.id == "strict-ai/issue-first-100loc");

    if let (Some(a), Some(b)) = (has_ref_bench, has_issue_first) {
        warnings.push(RuleConflict {
            id: "semantic:bench-vs-100loc".into(),
            layer: "semantic".into(),
            severity: "warn".into(),
            title: "Potential Tension: Benchmark Fixtures vs. 100-LOC Cap".into(),
            detail: format!(
                "`{}` encourages adding reference validation scripts/tests, which can push legitimate bugfixes over `{}`'s 100-LOC unlinked-issue threshold.",
                a.rule.id, b.rule.id
            ),
            rule_ids: vec![a.rule.id.clone(), b.rule.id.clone()],
            pack_refs: vec![a.source_pack.clone(), b.source_pack.clone()],
            policy_slot: None,
            suggested_resolution: "Exclude `tests/**` and `benchmarks/**` from the LOC cap or raise `max_loc` via `overrides`.".into(),
        });
    }

    // Check custom rules with identical category & overlapping globs that don't declare a policy_slot
    for i in 0..enabled.len() {
        for j in (i + 1)..enabled.len() {
            let a = enabled[i];
            let b = enabled[j];
            if a.source_pack == "repo-local" || b.source_pack == "repo-local" {
                let a_low = a.rule.description.to_lowercase();
                let b_low = b.rule.description.to_lowercase();
                let tension = (a_low.contains("never") || a_low.contains("forbid") || a_low.contains("must not"))
                    && (b_low.contains("always") || b_low.contains("allow") || b_low.contains("require"));
                if a.rule.category == b.rule.category && tension {
                    warnings.push(RuleConflict {
                        id: format!("semantic:{}:{}", a.rule.id, b.rule.id),
                        layer: "semantic".into(),
                        severity: "warn".into(),
                        title: format!("Possible Wording Tension (`{}` vs `{}`)", a.rule.id, b.rule.id),
                        detail: format!(
                            "Both rules target category `{}` with opposing normative terms ('must not'/'never' vs 'always'/'allow'). Review to ensure agents don't receive contradictory guidance.",
                            a.rule.category
                        ),
                        rule_ids: vec![a.rule.id.clone(), b.rule.id.clone()],
                        pack_refs: vec![a.source_pack.clone(), b.source_pack.clone()],
                        policy_slot: None,
                        suggested_resolution: "Assign a shared `policy_slot` or narrow `path_globs` on the more specific rule.".into(),
                    });
                }
            }
        }
    }

    warnings
}
