use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};

use crate::models::{
    LockedPackEntry, RepoRulesConfig, ResolvedRule, ResolvedRuleset, RuleConflict, RuleDefinition,
    RulePack, RulePackSummary, RulesLockfile,
};

pub fn hash_yaml(content: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(content.as_bytes());
    hex::encode(hasher.finalize())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemotePackRef {
    Github {
        owner: String,
        repo: String,
        path: String,
        git_ref: String,
    },
    Url(String),
}

/// Parses `github:owner/repo/path/to/pack.yaml@ref` or `https://...` remote pack references.
pub fn parse_remote_pack_ref(pack_ref: &str) -> Option<RemotePackRef> {
    let trimmed = pack_ref.trim();
    if let Some(rest) = trimmed.strip_prefix("github:") {
        let (path_part, git_ref) = match rest.rsplit_once('@') {
            Some((p, r)) if !r.trim().is_empty() => (p, r.trim().to_string()),
            _ => (rest, "main".to_string()),
        };
        let mut segs = path_part.splitn(3, '/');
        let owner = segs.next()?.trim();
        let repo = segs.next()?.trim();
        let path = segs.next()?.trim();
        if !owner.is_empty() && !repo.is_empty() && !path.is_empty() {
            return Some(RemotePackRef::Github {
                owner: owner.to_string(),
                repo: repo.to_string(),
                path: path.to_string(),
                git_ref,
            });
        }
    } else if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        return Some(RemotePackRef::Url(trimmed.to_string()));
    }
    None
}

pub fn builtin_packs() -> Vec<RulePack> {
    let packs = vec![
        RulePack {
            pack_ref: "builtin:core-scientific".into(),
            name: "Core Scientific Software".into(),
            version: "1.0.0".into(),
            description: "Foundational guardrails for scientific open-source projects: test tolerance integrity, RNG reproducibility, claim-vs-diff auditing, and AI disclosure.".into(),
            domain: "scientific".into(),
            default_exclude_paths: vec![],
            is_builtin: true,
            content_hash: String::new(),
            resolved_commit: None,
            source_url: None,
            rules: vec![
                RuleDefinition {
                    id: "sci/tolerance-integrity".into(),
                    title: "No Unjustified Test Tolerance Relaxation".into(),
                    description: "PRs must not loosen numerical tolerances (rtol, atol, pytest.approx, assert_relative_eq), delete assertions, or skip/ignore tests without an explicit mathematical justification.".into(),
                    severity: "blocker".into(),
                    category: "scientific_integrity".into(),
                    check_type: "hybrid".into(),
                    path_globs: vec!["**/*test*".into(), "**/tests/**".into()],
                    exclude_paths: vec![],
                    policy_slot: Some("tests.tolerance_relaxation".into()),
                    policy_value: Some("forbid_unjustified".into()),
                    params: BTreeMap::new(),
                    suggested_gate_profile: Some("sci-numerical-equiv".into()),
                    enabled: true,
                },
                RuleDefinition {
                    id: "sci/reproducibility-rng".into(),
                    title: "Deterministic Seeding & Reproducibility".into(),
                    description: "Stochastic algorithms, sampling heuristics, or randomized tests must accept an explicit seed and preserve deterministic reproducibility.".into(),
                    severity: "warn".into(),
                    category: "scientific_integrity".into(),
                    check_type: "hybrid".into(),
                    path_globs: vec!["**/*.rs".into(), "**/*.py".into(), "**/*.cpp".into(), "**/*.R".into()],
                    exclude_paths: vec![],
                    policy_slot: Some("numerics.rng_determinism".into()),
                    policy_value: Some("explicit_seed".into()),
                    params: BTreeMap::new(),
                    suggested_gate_profile: Some("sci-numerical-equiv".into()),
                    enabled: true,
                },
                RuleDefinition {
                    id: "sci/claim-vs-diff".into(),
                    title: "PR Claims Must Match Diff & Benchmarks".into(),
                    description: "Quantitative claims in the PR description (speedups, memory reductions, 'no behavioral change') must be substantiated by diff evidence or benchmark results.".into(),
                    severity: "warn".into(),
                    category: "scientific_integrity".into(),
                    check_type: "llm".into(),
                    path_globs: vec!["**/*".into()],
                    exclude_paths: vec![],
                    policy_slot: None,
                    policy_value: None,
                    params: BTreeMap::new(),
                    suggested_gate_profile: Some("bio-perf-rss".into()),
                    enabled: true,
                },
                RuleDefinition {
                    id: "sci/ai-disclosure".into(),
                    title: "Generative AI Assistance Disclosure".into(),
                    description: "Substantive AI-assisted contributions must disclose the tool used and confirm a human contributor verified and can explain every changed line.".into(),
                    severity: "warn".into(),
                    category: "ai_disclosure".into(),
                    check_type: "hybrid".into(),
                    path_globs: vec!["**/*".into()],
                    exclude_paths: vec![],
                    policy_slot: Some("ai.disclosure".into()),
                    policy_value: Some("required".into()),
                    params: BTreeMap::new(),
                    suggested_gate_profile: None,
                    enabled: true,
                },
                RuleDefinition {
                    id: "sci/concise-human-description".into(),
                    title: "Concise Human-Authored PR Description".into(),
                    description: "PR descriptions should clearly explain motivation and verification without bloated AI-generated filler.".into(),
                    severity: "info".into(),
                    category: "ai_disclosure".into(),
                    check_type: "llm".into(),
                    path_globs: vec!["**/*".into()],
                    exclude_paths: vec![],
                    policy_slot: Some("ai.pr_descriptions".into()),
                    policy_value: Some("human_concise".into()),
                    params: BTreeMap::new(),
                    suggested_gate_profile: None,
                    enabled: true,
                },
                RuleDefinition {
                    id: "sci/issue-first-large-pr".into(),
                    title: "Large Changes (>300 LOC) Require Linked Issue".into(),
                    description: "Non-trivial refactors or feature additions exceeding 300 changed lines should link a discussed GitHub issue before maintainer review.".into(),
                    severity: "warn".into(),
                    category: "intake".into(),
                    check_type: "deterministic".into(),
                    path_globs: vec!["**/*".into()],
                    exclude_paths: vec![],
                    policy_slot: Some("intake.issue_first_min_loc".into()),
                    policy_value: Some("300".into()),
                    params: BTreeMap::from([("max_loc".into(), serde_json::json!(300))]),
                    suggested_gate_profile: Some("sci-domain-signoff".into()),
                    enabled: true,
                },
            ],
        },
        RulePack {
            pack_ref: "builtin:bioinformatics".into(),
            name: "Bioinformatics & Genomics".into(),
            version: "1.0.0".into(),
            description: "Domain-specific checks for sequence analysis, alignment, and genomics software: 0/1-based coordinates, strand invariance, malformed input safety, reference dataset validation, and peak-RSS streaming.".into(),
            domain: "bioinformatics".into(),
            default_exclude_paths: vec![],
            is_builtin: true,
            content_hash: String::new(),
            resolved_commit: None,
            source_url: None,
            rules: vec![
                RuleDefinition {
                    id: "bio/coordinate-bounds".into(),
                    title: "0-Based vs 1-Based Coordinate Convention Safety".into(),
                    description: "Edits to genomic interval arithmetic (BED 0-based half-open vs. GTF/GFF/VCF/SAM 1-based closed) must include boundary tests for single-base intervals, chromosome start/end, and format conversions.".into(),
                    severity: "blocker".into(),
                    category: "bioinformatics".into(),
                    check_type: "hybrid".into(),
                    path_globs: vec!["**/*.rs".into(), "**/*.py".into(), "**/*.c".into(), "**/*.cpp".into()],
                    exclude_paths: vec![],
                    policy_slot: Some("bio.coordinate_convention".into()),
                    policy_value: Some("explicit_format_checked".into()),
                    params: BTreeMap::new(),
                    suggested_gate_profile: Some("bio-coord-edge-cases".into()),
                    enabled: true,
                },
                RuleDefinition {
                    id: "bio/strand-revcomp-invariants".into(),
                    title: "Reverse-Strand & Reverse-Complement Invariants".into(),
                    description: "Changes affecting stranded features, k-mer canonicalization, or reverse-complement alignment must verify both forward (+) and reverse (-) strand parity.".into(),
                    severity: "warn".into(),
                    category: "bioinformatics".into(),
                    check_type: "llm".into(),
                    path_globs: vec!["**/*.rs".into(), "**/*.py".into()],
                    exclude_paths: vec![],
                    policy_slot: None,
                    policy_value: None,
                    params: BTreeMap::new(),
                    suggested_gate_profile: Some("bio-coord-edge-cases".into()),
                    enabled: true,
                },
                RuleDefinition {
                    id: "bio/malformed-empty-inputs".into(),
                    title: "Graceful Handling of Empty/Malformed Bio Formats".into(),
                    description: "Parsers for FASTQ, FASTA, BAM/SAM, VCF, and GTF must return typed errors rather than panicking on empty files, truncated gzip streams, or headerless inputs.".into(),
                    severity: "warn".into(),
                    category: "bioinformatics".into(),
                    check_type: "hybrid".into(),
                    path_globs: vec!["**/*.rs".into(), "**/*.py".into()],
                    exclude_paths: vec![],
                    policy_slot: None,
                    policy_value: None,
                    params: BTreeMap::new(),
                    suggested_gate_profile: Some("bio-coord-edge-cases".into()),
                    enabled: true,
                },
                RuleDefinition {
                    id: "bio/reference-dataset-validation".into(),
                    title: "Algorithmic Changes Require Reference Cohort Benchmark".into(),
                    description: "Changes to indexing, minimizer/k-mer hashing, alignment scoring, or abundance/variant quantification must report accuracy equivalence on a standard reference dataset.".into(),
                    severity: "blocker".into(),
                    category: "bioinformatics".into(),
                    check_type: "llm".into(),
                    path_globs: vec!["src/**".into(), "**/*.rs".into(), "**/*.py".into()],
                    exclude_paths: vec!["docs/**".into(), "**/*.md".into()],
                    policy_slot: Some("validation.algorithmic_change".into()),
                    policy_value: Some("reference_dataset_required".into()),
                    params: BTreeMap::new(),
                    suggested_gate_profile: Some("bio-ref-cohort".into()),
                    enabled: true,
                },
                RuleDefinition {
                    id: "bio/phred-and-stat-defaults".into(),
                    title: "No Silent Shifts to Phred, MAPQ, or Statistical Defaults".into(),
                    description: "Changes to default Phred offset (33 vs 64), MAPQ cutoffs, k-mer length, gap penalties, or FDR/p-value thresholds must be explicitly documented with backwards-compatibility notes.".into(),
                    severity: "blocker".into(),
                    category: "bioinformatics".into(),
                    check_type: "hybrid".into(),
                    path_globs: vec!["**/*.rs".into(), "**/*.py".into()],
                    exclude_paths: vec![],
                    policy_slot: Some("bio.default_param_stability".into()),
                    policy_value: Some("explicit_migration_note".into()),
                    params: BTreeMap::new(),
                    suggested_gate_profile: Some("bio-ref-cohort".into()),
                    enabled: true,
                },
                RuleDefinition {
                    id: "bio/peak-memory-streaming".into(),
                    title: "Streaming I/O & Peak RSS Memory Guardrail".into(),
                    description: "Avoid materializing entire FASTQ/BAM/VCF files or full genome arrays in memory; large-input paths should stream records and document peak RSS impact.".into(),
                    severity: "warn".into(),
                    category: "bioinformatics".into(),
                    check_type: "llm".into(),
                    path_globs: vec!["src/**".into(), "**/*.rs".into(), "**/*.py".into()],
                    exclude_paths: vec!["tests/**".into()],
                    policy_slot: Some("bio.memory_budget".into()),
                    policy_value: Some("streaming_preferred".into()),
                    params: BTreeMap::from([("max_rss_gb".into(), serde_json::json!(4))]),
                    suggested_gate_profile: Some("bio-perf-rss".into()),
                    enabled: true,
                },
            ],
        },
        RulePack {
            pack_ref: "builtin:strict-ai-intake".into(),
            name: "Strict AI Intake (NumPy/SciPy Style)".into(),
            version: "1.0.0".into(),
            description: "High-friction AI policy modeled on NumPy/SciPy/Astropy: bans AI-generated PR descriptions and enforces issue-first above 100 LOC. Composing with Core Scientific highlights policy-slot conflict resolution.".into(),
            domain: "scientific".into(),
            default_exclude_paths: vec![],
            is_builtin: true,
            content_hash: String::new(),
            resolved_commit: None,
            source_url: None,
            rules: vec![
                RuleDefinition {
                    id: "strict-ai/forbid-ai-pr-body".into(),
                    title: "Ban AI-Generated PR Descriptions & Comments".into(),
                    description: "PR descriptions and review responses must be written strictly by a human; boilerplate LLM summaries are rejected immediately.".into(),
                    severity: "blocker".into(),
                    category: "ai_disclosure".into(),
                    check_type: "llm".into(),
                    path_globs: vec!["**/*".into()],
                    exclude_paths: vec![],
                    policy_slot: Some("ai.pr_descriptions".into()),
                    policy_value: Some("forbid".into()),
                    params: BTreeMap::new(),
                    suggested_gate_profile: None,
                    enabled: true,
                },
                RuleDefinition {
                    id: "strict-ai/issue-first-100loc".into(),
                    title: "Strict Issue-First Mandate (>100 LOC)".into(),
                    description: "Any PR changing more than 100 lines without an approved linked issue is closed pending maintainer buy-in.".into(),
                    severity: "blocker".into(),
                    category: "intake".into(),
                    check_type: "deterministic".into(),
                    path_globs: vec!["**/*".into()],
                    exclude_paths: vec![],
                    policy_slot: Some("intake.issue_first_min_loc".into()),
                    policy_value: Some("100".into()),
                    params: BTreeMap::from([("max_loc".into(), serde_json::json!(100))]),
                    suggested_gate_profile: None,
                    enabled: true,
                },
            ],
        },
    ];

    packs
        .into_iter()
        .map(|mut p| {
            let serialized = serde_yaml::to_string(&p).unwrap_or_default();
            p.content_hash = hash_yaml(&serialized);
            p
        })
        .collect()
}

pub fn default_bioinformatics_repo_rules_yaml() -> String {
    let config = RepoRulesConfig {
        version: "1".into(),
        extends: vec![
            "builtin:core-scientific".into(),
            "builtin:bioinformatics".into(),
        ],
        exclude_paths: vec!["target/**".into(), "docs/assets/**".into()],
        overrides: BTreeMap::new(),
        disable: vec![],
        rules: vec![],
    };
    serde_yaml::to_string(&config).unwrap_or_default()
}

pub fn parse_repo_rules_config(yaml: &str) -> Result<RepoRulesConfig> {
    if yaml.trim().is_empty() {
        return Ok(RepoRulesConfig {
            version: "1".into(),
            extends: vec!["builtin:core-scientific".into()],
            ..Default::default()
        });
    }
    serde_yaml::from_str(yaml).context("invalid .aprocalypse/rules.yaml syntax")
}

/// Checks whether two glob lists could match overlapping paths.
fn globs_may_overlap(a: &[String], b: &[String]) -> bool {
    if a.is_empty() || b.is_empty() {
        return true;
    }
    let is_wild = |list: &[String]| {
        list.iter()
            .any(|g| g == "**/*" || g == "*" || g == "**" || g == "src/**")
    };
    if is_wild(a) || is_wild(b) {
        return true;
    }
    let set_a: HashSet<&str> = a.iter().map(String::as_str).collect();
    if b.iter().any(|g| set_a.contains(g.as_str())) {
        return true;
    }
    // Compare extensions if both specify `**/*.ext`
    let exts = |list: &[String]| -> HashSet<String> {
        list.iter()
            .filter_map(|g| g.rsplit('.').next().map(|s| s.to_lowercase()))
            .collect()
    };
    !exts(a).is_disjoint(&exts(b))
}

/// Resolves layered rule packs + local rules + overrides and runs deterministic conflict detection (Layers 1 & 2).
pub fn resolve_ruleset(
    yaml: &str,
    custom_packs: &[RulePack],
) -> Result<ResolvedRuleset> {
    let config = parse_repo_rules_config(yaml)?;
    let mut all_packs: HashMap<String, RulePack> = HashMap::new();
    for p in builtin_packs() {
        all_packs.insert(p.pack_ref.clone(), p);
    }
    for p in custom_packs {
        all_packs.insert(p.pack_ref.clone(), p.clone());
    }

    let mut active_packs = Vec::new();
    let mut locked_packs: Vec<LockedPackEntry> = Vec::new();
    let mut conflicts: Vec<RuleConflict> = Vec::new();
    let mut rule_map: BTreeMap<String, ResolvedRule> = BTreeMap::new();
    let mut seen_pack_defs: HashMap<String, Vec<String>> = HashMap::new();

    for pack_ref in &config.extends {
        if let Some(pack) = all_packs.get(pack_ref) {
            active_packs.push(RulePackSummary {
                pack_ref: pack.pack_ref.clone(),
                name: pack.name.clone(),
                version: pack.version.clone(),
                description: pack.description.clone(),
                domain: pack.domain.clone(),
                rule_count: pack.rules.len(),
                is_builtin: pack.is_builtin,
                content_hash: pack.content_hash.clone(),
                resolved_commit: pack.resolved_commit.clone(),
            });
            let source_kind = if pack.is_builtin {
                "builtin"
            } else if pack.pack_ref.starts_with("github:") {
                "github"
            } else if pack.pack_ref.starts_with("http://") || pack.pack_ref.starts_with("https://") {
                "url"
            } else {
                "local"
            };
            locked_packs.push(LockedPackEntry {
                pack_ref: pack.pack_ref.clone(),
                source_kind: source_kind.into(),
                version: pack.version.clone(),
                resolved_commit: pack.resolved_commit.clone(),
                source_url: pack.source_url.clone(),
                sha256: pack.content_hash.clone(),
                rule_count: pack.rules.len(),
            });

            for rule in &pack.rules {
                seen_pack_defs
                    .entry(rule.id.clone())
                    .or_default()
                    .push(pack_ref.clone());

                rule_map.insert(
                    rule.id.clone(),
                    ResolvedRule {
                        rule: rule.clone(),
                        source_pack: pack_ref.clone(),
                        overridden_by: None,
                        effective_enabled: rule.enabled,
                    },
                );
            }
        } else {
            conflicts.push(RuleConflict {
                id: format!("missing-pack:{}", pack_ref),
                layer: "structural".into(),
                severity: "error".into(),
                title: format!("Unknown Rule Pack: {pack_ref}"),
                detail: format!(
                    "Pack '{pack_ref}' is listed in `extends` but is not installed as a built-in or custom pack."
                ),
                rule_ids: vec![],
                pack_refs: vec![pack_ref.clone()],
                policy_slot: None,
                suggested_resolution: format!(
                    "Import pack '{pack_ref}' in the Rules Studio or remove it from `extends`."
                ),
            });
        }
    }

    // Layer 1a: Sibling pack rule-ID collision without explicit override
    for (rule_id, pack_list) in &seen_pack_defs {
        if pack_list.len() > 1 && !config.overrides.contains_key(rule_id) {
            conflicts.push(RuleConflict {
                id: format!("dup-id:{}", rule_id),
                layer: "structural".into(),
                severity: "error".into(),
                title: format!("Duplicate Rule ID `{rule_id}` Across Packs"),
                detail: format!(
                    "Packs [{}] all define rule `{rule_id}` without an explicit repo-level override.",
                    pack_list.join(", ")
                ),
                rule_ids: vec![rule_id.clone()],
                pack_refs: pack_list.clone(),
                policy_slot: None,
                suggested_resolution: format!(
                    "Add `{rule_id}` under `overrides:` to explicitly lock its severity/parameters."
                ),
            });
        }
    }

    // Add repo-local rules
    for local_rule in &config.rules {
        let overridden_by = if rule_map.contains_key(&local_rule.id) {
            Some("repo-local".to_string())
        } else {
            None
        };
        rule_map.insert(
            local_rule.id.clone(),
            ResolvedRule {
                effective_enabled: local_rule.enabled,
                rule: local_rule.clone(),
                source_pack: "repo-local".into(),
                overridden_by,
            },
        );
    }

    // Apply `disable` and `overrides` + detect Layer 1b contradictions
    let disabled_set: HashSet<&str> = config.disable.iter().map(String::as_str).collect();
    for (rule_id, ov) in &config.overrides {
        if disabled_set.contains(rule_id.as_str()) && ov.enabled == Some(true) {
            conflicts.push(RuleConflict {
                id: format!("disable-override-clash:{}", rule_id),
                layer: "structural".into(),
                severity: "error".into(),
                title: format!("Rule `{rule_id}` Both Disabled and Force-Enabled"),
                detail: format!(
                    "`{rule_id}` is listed in `disable:` while `overrides.{rule_id}.enabled` is set to `true`."
                ),
                rule_ids: vec![rule_id.clone()],
                pack_refs: vec!["repo-local".into()],
                policy_slot: None,
                suggested_resolution: format!("Remove `{rule_id}` from either `disable:` or `overrides:`."),
            });
        }

        if let Some(entry) = rule_map.get_mut(rule_id) {
            if let Some(sev) = &ov.severity {
                entry.rule.severity = sev.clone();
            }
            if let Some(en) = ov.enabled {
                entry.effective_enabled = en;
                entry.rule.enabled = en;
            }
            if let Some(pv) = &ov.policy_value {
                entry.rule.policy_value = Some(pv.clone());
            }
            if let Some(globs) = &ov.path_globs {
                entry.rule.path_globs = globs.clone();
            }
            if let Some(params) = &ov.params {
                for (k, v) in params {
                    entry.rule.params.insert(k.clone(), v.clone());
                }
            }
            entry.overridden_by = Some("repo-override".into());
        }
    }

    for dis_id in &config.disable {
        if let Some(entry) = rule_map.get_mut(dis_id)
            && config
                .overrides
                .get(dis_id)
                .and_then(|o| o.enabled)
                != Some(true)
        {
            entry.effective_enabled = false;
            entry.overridden_by = Some("repo-disable".into());
        }
    }

    // Layer 1c: Shadowed path_globs warning
    for resolved in rule_map.values() {
        if !resolved.effective_enabled || resolved.rule.path_globs.is_empty() {
            continue;
        }
        let all_excluded = resolved.rule.path_globs.iter().all(|g| {
            config
                .exclude_paths
                .iter()
                .any(|ex| ex == g || (ex == "**/*" && g != "**/*"))
        });
        if all_excluded {
            conflicts.push(RuleConflict {
                id: format!("shadowed-glob:{}", resolved.rule.id),
                layer: "structural".into(),
                severity: "warn".into(),
                title: format!("Rule `{}` Shadowed by `exclude_paths`", resolved.rule.id),
                detail: format!(
                    "All path_globs ({}) for `{}` are excluded by repo-level `exclude_paths`.",
                    resolved.rule.path_globs.join(", "),
                    resolved.rule.id
                ),
                rule_ids: vec![resolved.rule.id.clone()],
                pack_refs: vec![resolved.source_pack.clone()],
                policy_slot: resolved.rule.policy_slot.clone(),
                suggested_resolution: "Adjust `exclude_paths` or override `path_globs` for this rule.".into(),
            });
        }
    }

    // Layer 2: Typed Policy-Slot Contradiction Detector
    let mut by_slot: BTreeMap<String, Vec<&ResolvedRule>> = BTreeMap::new();
    for resolved in rule_map.values() {
        if !resolved.effective_enabled {
            continue;
        }
        if let Some(slot) = &resolved.rule.policy_slot {
            by_slot.entry(slot.clone()).or_default().push(resolved);
        }
    }

    for (slot, entries) in by_slot {
        if entries.len() < 2 {
            continue;
        }
        for i in 0..entries.len() {
            for j in (i + 1)..entries.len() {
                let a = entries[i];
                let b = entries[j];
                if a.rule.policy_value != b.rule.policy_value
                    && globs_may_overlap(&a.rule.path_globs, &b.rule.path_globs)
                {
                    let val_a = a.rule.policy_value.as_deref().unwrap_or("<unset>");
                    let val_b = b.rule.policy_value.as_deref().unwrap_or("<unset>");
                    conflicts.push(RuleConflict {
                        id: format!("slot-conflict:{}:{}:{}", slot, a.rule.id, b.rule.id),
                        layer: "policy_slot".into(),
                        severity: "error".into(),
                        title: format!("Policy Slot Conflict on `{slot}`"),
                        detail: format!(
                            "`{}` ({}) sets `{slot} = {val_a}`, while `{}` ({}) sets `{slot} = {val_b}` on overlapping file globs.",
                            a.rule.id, a.source_pack, b.rule.id, b.source_pack
                        ),
                        rule_ids: vec![a.rule.id.clone(), b.rule.id.clone()],
                        pack_refs: vec![a.source_pack.clone(), b.source_pack.clone()],
                        policy_slot: Some(slot.clone()),
                        suggested_resolution: format!(
                            "Disable either `{}` or `{}` in `disable:`, or narrow one rule's `path_globs`.",
                            a.rule.id, b.rule.id
                        ),
                    });
                }
            }
        }
    }

    let rules: Vec<ResolvedRule> = rule_map.into_values().collect();
    let lock_material = serde_json::to_string(&(&active_packs, &rules)).unwrap_or_default();
    let full_hash = hash_yaml(&lock_material);
    let lock_hash = full_hash[..16].to_string();
    let lockfile = RulesLockfile {
        schema_version: "1".into(),
        generated_at: chrono::Utc::now().to_rfc3339(),
        ruleset_hash: full_hash,
        packs: locked_packs,
    };

    Ok(ResolvedRuleset {
        config,
        active_packs,
        rules,
        conflicts,
        lock_hash,
        lockfile,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_policy_slot_conflicts_when_composing_strict_and_core_packs() {
        let yaml = r#"
version: "1"
extends:
  - builtin:core-scientific
  - builtin:strict-ai-intake
"#;
        let resolved = resolve_ruleset(yaml, &[]).expect("should resolve");
        let slot_conflicts: Vec<_> = resolved
            .conflicts
            .iter()
            .filter(|c| c.layer == "policy_slot")
            .collect();
        assert_eq!(slot_conflicts.len(), 2);
        assert!(slot_conflicts
            .iter()
            .any(|c| c.policy_slot.as_deref() == Some("ai.pr_descriptions")));
        assert!(slot_conflicts
            .iter()
            .any(|c| c.policy_slot.as_deref() == Some("intake.issue_first_min_loc")));
    }

    #[test]
    fn disabling_conflicting_rule_clears_slot_conflict() {
        let yaml = r#"
version: "1"
extends:
  - builtin:core-scientific
  - builtin:strict-ai-intake
disable:
  - sci/concise-human-description
  - sci/issue-first-large-pr
"#;
        let resolved = resolve_ruleset(yaml, &[]).expect("should resolve");
        assert!(resolved.conflicts.is_empty());
    }
}
