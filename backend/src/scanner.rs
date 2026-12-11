use regex::Regex;
use std::collections::BTreeMap;
use std::sync::OnceLock;
use tree_sitter::{Language, Node, Parser};

use crate::models::{PullRequest, StaticFlag};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScanLang {
    Rust,
    Python,
    C,
    Cpp,
    R,
}

impl ScanLang {
    fn from_path(path: &str) -> Option<Self> {
        let ext = path.rsplit('.').next()?.to_lowercase();
        match ext.as_str() {
            "rs" => Some(Self::Rust),
            "py" | "pyi" => Some(Self::Python),
            "c" | "h" => Some(Self::C),
            "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => Some(Self::Cpp),
            "r" => Some(Self::R),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Rust => "ast:rust",
            Self::Python => "ast:python",
            Self::C => "ast:c",
            Self::Cpp => "ast:cpp",
            Self::R => "ast:r",
        }
    }

    fn ts_language(self) -> Language {
        match self {
            Self::Rust => tree_sitter_rust::LANGUAGE.into(),
            Self::Python => tree_sitter_python::LANGUAGE.into(),
            Self::C => tree_sitter_c::LANGUAGE.into(),
            Self::Cpp => tree_sitter_cpp::LANGUAGE.into(),
            Self::R => tree_sitter_r::LANGUAGE.into(),
        }
    }
}

fn is_test_path(path: &str) -> bool {
    let lower = path.to_lowercase();
    lower.contains("test")
        || lower.starts_with("tests/")
        || lower.contains("/tests/")
        || lower.ends_with("_spec.rs")
        || lower.ends_with("_test.py")
        || lower.contains("testthat")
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

fn is_bio_parser_path(path: &str) -> bool {
    let lower = path.to_lowercase();
    ["fastq", "fasta", "bam", "sam", "vcf", "gtf", "gff", "bed", "bgzf", "io/"]
        .iter()
        .any(|kw| lower.contains(kw))
}

const COORD_IDENTS: &[&str] = &[
    "start",
    "end",
    "pos",
    "offset",
    "exon_start",
    "exon_end",
    "bed_start",
    "bed_end",
    "gtf_start",
    "gtf_end",
    "chrom_start",
    "chrom_end",
    "ref_pos",
    "tx_start",
    "tx_end",
];

const SCIENTIFIC_DEFAULT_IDENTS: &[&str] = &[
    "default_value",
    "kmer_size",
    "k_size",
    "default_minimizer_w",
    "minimizer_w",
    "syncmer_s",
    "phred",
    "mapq",
    "min_mapq",
    "min_qual",
    "fdr",
    "alpha",
    "p_val",
    "pval",
    "gap_open",
    "gap_extend",
    "seed",
    "max_iter",
];

const TOL_IDENTS: &[&str] = &["rtol", "atol", "abs_tol", "rel_tol", "epsilon", "tol", "tolerance"];

#[derive(Default)]
struct AstFacts {
    assertions: usize,
    skips: usize,
    tolerances: Vec<(String, f64)>,
    defaults: BTreeMap<String, String>,
    coord_arith_ops: usize,
    parser_panics: usize,
}

fn node_text<'a>(node: Node<'a>, src: &'a str) -> &'a str {
    node.utf8_text(src.as_bytes()).unwrap_or("")
}

fn parse_number_literal(text: &str) -> Option<f64> {
    let clean = text.trim().trim_matches('"').trim_matches('\'').replace('_', "");
    clean.parse::<f64>().ok()
}

fn is_comment_or_string(kind: &str) -> bool {
    kind.contains("comment") || kind.contains("string")
}

/// Walks a tree-sitter AST node recursively to extract scientific & bioinformatics facts.
fn walk_ast(node: Node<'_>, src: &str, lang: ScanLang, facts: &mut AstFacts) {
    let kind = node.kind();

    // Never inspect inside comments — eliminates comment false positives!
    if kind.contains("comment") {
        return;
    }

    match lang {
        ScanLang::Rust => {
            if kind == "macro_invocation" {
                let txt = node_text(node, src);
                let head = txt.split('!').next().unwrap_or("").trim();
                if matches!(
                    head,
                    "assert"
                        | "assert_eq"
                        | "assert_ne"
                        | "debug_assert"
                        | "debug_assert_eq"
                        | "assert_relative_eq"
                        | "assert_abs_diff_eq"
                ) {
                    facts.assertions += 1;
                    extract_tolerances_from_text(txt, &mut facts.tolerances);
                } else if head == "panic" || head == "unimplemented" || head == "todo" {
                    facts.parser_panics += 1;
                }
            } else if kind == "attribute_item" {
                let txt = node_text(node, src);
                if txt.contains("ignore") {
                    facts.skips += 1;
                }
                if txt.contains("default_value") {
                    extract_default_assigns_from_text(txt, &mut facts.defaults);
                }
            } else if kind == "const_item" || kind == "let_declaration" || kind == "field_initializer" {
                let txt = node_text(node, src);
                extract_default_assigns_from_text(txt, &mut facts.defaults);
            } else if kind == "call_expression" {
                let txt = node_text(node, src);
                if txt.ends_with(".unwrap()") || txt.contains(".expect(") {
                    facts.parser_panics += 1;
                }
            } else if kind == "binary_expression" || kind == "range_expression" {
                let txt = node_text(node, src).to_lowercase();
                if COORD_IDENTS.iter().any(|id| txt.contains(id))
                    && (txt.contains("+ 1")
                        || txt.contains("- 1")
                        || txt.contains("+1")
                        || txt.contains("-1")
                        || txt.contains("..=")
                        || txt.contains("saturating_sub(1)"))
                {
                    facts.coord_arith_ops += 1;
                }
            }
        }
        ScanLang::Python => {
            if kind == "assert_statement" {
                facts.assertions += 1;
                extract_tolerances_from_text(node_text(node, src), &mut facts.tolerances);
            } else if kind == "decorator" {
                let txt = node_text(node, src).to_lowercase();
                if txt.contains("skip") || txt.contains("xfail") {
                    facts.skips += 1;
                }
            } else if kind == "call" {
                let txt = node_text(node, src);
                let low = txt.to_lowercase();
                if low.contains("allclose")
                    || low.contains("isclose")
                    || low.contains("approx")
                    || low.contains("assert_almost_equal")
                    || low.contains("assertequal")
                {
                    extract_tolerances_from_text(txt, &mut facts.tolerances);
                }
            } else if kind == "default_parameter"
                || kind == "typed_default_parameter"
                || kind == "assignment"
                || kind == "keyword_argument"
            {
                let txt = node_text(node, src);
                extract_default_assigns_from_text(txt, &mut facts.defaults);
            } else if kind == "binary_operator" {
                let txt = node_text(node, src).to_lowercase();
                if COORD_IDENTS.iter().any(|id| txt.contains(id))
                    && (txt.contains("+ 1") || txt.contains("- 1") || txt.contains("+1") || txt.contains("-1"))
                {
                    facts.coord_arith_ops += 1;
                }
            }
        }
        ScanLang::C | ScanLang::Cpp => {
            if kind == "call_expression" {
                let txt = node_text(node, src);
                let head = txt.split('(').next().unwrap_or("").trim();
                if head == "assert"
                    || head.starts_with("ASSERT_")
                    || head.starts_with("EXPECT_")
                    || head.starts_with("REQUIRE")
                    || head.starts_with("CHECK")
                {
                    facts.assertions += 1;
                    extract_tolerances_from_text(txt, &mut facts.tolerances);
                }
            } else if kind == "optional_parameter_declaration"
                || kind == "init_declarator"
                || kind == "assignment_expression"
            {
                extract_default_assigns_from_text(node_text(node, src), &mut facts.defaults);
            } else if kind == "binary_expression" {
                let txt = node_text(node, src).to_lowercase();
                if COORD_IDENTS.iter().any(|id| txt.contains(id))
                    && (txt.contains("+ 1") || txt.contains("- 1") || txt.contains("+1") || txt.contains("-1"))
                {
                    facts.coord_arith_ops += 1;
                }
            }
        }
        ScanLang::R => {
            if kind == "call" {
                let txt = node_text(node, src);
                let head = txt.split('(').next().unwrap_or("").trim();
                if head.starts_with("expect_") || head == "stopifnot" {
                    facts.assertions += 1;
                    extract_tolerances_from_text(txt, &mut facts.tolerances);
                } else if head == "skip" || head == "skip_if" || head == "skip_on_cran" {
                    facts.skips += 1;
                }
            } else if kind == "parameter" || kind == "binary_operator" {
                let txt = node_text(node, src);
                extract_default_assigns_from_text(txt, &mut facts.defaults);
                let low = txt.to_lowercase();
                if kind == "binary_operator"
                    && COORD_IDENTS.iter().any(|id| low.contains(id))
                    && (low.contains("+ 1") || low.contains("- 1") || low.contains("+1") || low.contains("-1"))
                {
                    facts.coord_arith_ops += 1;
                }
            }
        }
    }

    if is_comment_or_string(kind) {
        return;
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_ast(child, src, lang, facts);
    }
}

fn extract_tolerances_from_text(text: &str, out: &mut Vec<(String, f64)>) {
    static TOL_RE: OnceLock<Regex> = OnceLock::new();
    let re = TOL_RE.get_or_init(|| {
        Regex::new(r"(?i)\b(rtol|atol|abs_tol|rel_tol|epsilon|tolerance|tol)\s*[:=]\s*([0-9]+(?:\.[0-9]+)?(?:e[+-]?[0-9]+)?)")
            .unwrap()
    });
    for cap in re.captures_iter(text) {
        let key = cap[1].to_lowercase();
        if TOL_IDENTS.contains(&key.as_str())
            && let Some(val) = parse_number_literal(&cap[2])
        {
            out.push((key, val));
        }
    }
}

fn extract_default_assigns_from_text(text: &str, out: &mut BTreeMap<String, String>) {
    static DEF_RE: OnceLock<Regex> = OnceLock::new();
    let re = DEF_RE.get_or_init(|| {
        Regex::new(r#"(?i)\b(default_value|kmer_size|k_size|default_minimizer_w|minimizer_w|syncmer_s|phred|mapq|min_mapq|min_qual|fdr|alpha|p_val|pval|gap_open|gap_extend|seed|max_iter)\b(?:\s*:\s*[A-Za-z0-9_<>]+)?\s*[:=]\s*"?([A-Za-z0-9_.\-]+)"?"#)
            .unwrap()
    });
    for cap in re.captures_iter(text) {
        let key = cap[1].to_lowercase();
        if SCIENTIFIC_DEFAULT_IDENTS.contains(&key.as_str()) {
            out.insert(key, cap[2].to_string());
        }
    }
}

/// Wraps diff hunk lines into a parseable snippet so tree-sitter builds rich CST nodes even for fragments.
fn parse_diff_snippet(lang: ScanLang, lines: &[&str]) -> AstFacts {
    let mut facts = AstFacts::default();
    if lines.is_empty() {
        return facts;
    }
    let joined = lines.join("\n");
    let wrapped = match lang {
        ScanLang::Rust => format!("fn __aprocolypse_hunk__() {{\n{joined}\n}}\n{joined}\n"),
        ScanLang::C | ScanLang::Cpp => format!("void __aprocolypse_hunk__() {{\n{joined}\n}}\n{joined}\n"),
        ScanLang::Python => {
            // Dedent minimal leading whitespace so indented diff blocks parse cleanly as Python statements
            let min_indent = lines
                .iter()
                .filter(|l| !l.trim().is_empty())
                .map(|l| l.len() - l.trim_start().len())
                .min()
                .unwrap_or(0);
            lines
                .iter()
                .map(|l| if l.len() >= min_indent { &l[min_indent..] } else { l.trim_start() })
                .collect::<Vec<_>>()
                .join("\n")
        }
        ScanLang::R => joined.clone(),
    };

    let mut parser = Parser::new();
    if parser.set_language(&lang.ts_language()).is_err() {
        return facts;
    }

    // Parse primary snippet; for Rust/C/C++ parse only the first valid block to avoid double counting
    let target = match lang {
        ScanLang::Rust => {
            let trimmed = joined.trim_start();
            if trimmed.starts_with("pub ")
                || trimmed.starts_with("fn ")
                || trimmed.starts_with("struct ")
                || trimmed.starts_with("impl ")
                || trimmed.starts_with("const ")
                || trimmed.starts_with("#[")
            {
                joined
            } else {
                format!("fn __aprocolypse_hunk__() {{\n{joined}\n}}\n")
            }
        }
        ScanLang::C | ScanLang::Cpp => {
            let trimmed = joined.trim_start();
            if trimmed.contains('{') && trimmed.contains('(') && !trimmed.starts_with("if ") {
                joined
            } else {
                format!("void __aprocolypse_hunk__() {{\n{joined}\n}}\n")
            }
        }
        ScanLang::Python | ScanLang::R => wrapped,
    };

    if let Some(tree) = parser.parse(&target, None) {
        walk_ast(tree.root_node(), &target, lang, &mut facts);
    }
    facts
}

/// Deterministic zero-token scientific & bioinformatics scanner powered by tree-sitter ASTs
/// (Rust, Python, C, C++, R) with heuristic fallback for non-code files & PR descriptions.
pub fn scan_pr(pr: &PullRequest) -> Vec<StaticFlag> {
    let mut flags = Vec::new();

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
        let mut removed_lines: Vec<&str> = Vec::new();
        let mut added_lines: Vec<&str> = Vec::new();

        for line in file.patch.lines() {
            if line.starts_with("---") || line.starts_with("+++") || line.starts_with("@@") {
                continue;
            }
            if let Some(rest) = line.strip_prefix('-') {
                removed_lines.push(rest);
            } else if let Some(rest) = line.strip_prefix('+') {
                added_lines.push(rest);
            }
        }

        let (removed_facts, added_facts, source_label) = match ScanLang::from_path(&file.path) {
            Some(lang) => (
                parse_diff_snippet(lang, &removed_lines),
                parse_diff_snippet(lang, &added_lines),
                lang.label().to_string(),
            ),
            None => {
                // Lightweight fallback for non-AST text/config files
                let mut rf = AstFacts::default();
                let mut af = AstFacts::default();
                for l in &removed_lines {
                    extract_tolerances_from_text(l, &mut rf.tolerances);
                    extract_default_assigns_from_text(l, &mut rf.defaults);
                }
                for l in &added_lines {
                    extract_tolerances_from_text(l, &mut af.tolerances);
                    extract_default_assigns_from_text(l, &mut af.defaults);
                }
                (rf, af, "heuristic".to_string())
            }
        };

        // 1. Tolerance weakening check (deduplicated per file + key)
        let mut seen_tol_keys = std::collections::HashSet::new();
        for (key, new_v) in &added_facts.tolerances {
            if !seen_tol_keys.insert(key.clone()) {
                continue;
            }
            if let Some((_, old_v)) = removed_facts.tolerances.iter().find(|(k, _)| k == key)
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
                    analysis_source: source_label.clone(),
                });
            }
        }

        // 2. Deleted assertions or skipped tests (AST-verified!)
        if is_test_path(&file.path)
            && removed_facts.assertions > added_facts.assertions
            && removed_facts.assertions >= 1
        {
            flags.push(StaticFlag {
                code: "ASSERTIONS_REMOVED".into(),
                title: format!(
                    "Test assertions reduced ({} removed vs {} added)",
                    removed_facts.assertions, added_facts.assertions
                ),
                severity: "blocker".into(),
                category: "tolerance_weakening".into(),
                file: Some(file.path.clone()),
                line: None,
                evidence: format!(
                    "AST scan detected a net reduction in test assertions inside `{}`.",
                    file.path
                ),
                rule_hint: Some("sci/tolerance-integrity".into()),
                analysis_source: source_label.clone(),
            });
        }

        if is_test_path(&file.path) && added_facts.skips > removed_facts.skips {
            let delta = added_facts.skips - removed_facts.skips;
            flags.push(StaticFlag {
                code: "TEST_SKIPPED".into(),
                title: format!("Added {delta} test skip/ignore attribute(s)"),
                severity: "blocker".into(),
                category: "tolerance_weakening".into(),
                file: Some(file.path.clone()),
                line: None,
                evidence: format!(
                    "Diff introduces skip/xfail/#[ignore] in `{}`.",
                    file.path
                ),
                rule_hint: Some("sci/tolerance-integrity".into()),
                analysis_source: source_label.clone(),
            });
        }

        // 3. Bioinformatics coordinate & indexing hazard (AST binary_expression / range_expression!)
        if !is_test_path(&file.path)
            && (added_facts.coord_arith_ops > 0 || is_bio_coord_path(&file.path))
        {
            if added_facts.coord_arith_ops > 0 && !has_added_tests {
                flags.push(StaticFlag {
                    code: "BIO_COORD_UNTESTED".into(),
                    title: "Genomic coordinate arithmetic modified without boundary tests".into(),
                    severity: "blocker".into(),
                    category: "coordinate_hazard".into(),
                    file: Some(file.path.clone()),
                    line: None,
                    evidence: format!(
                        "Found {} AST coordinate offset expression(s) in `{}` with no corresponding test additions.",
                        added_facts.coord_arith_ops, file.path
                    ),
                    rule_hint: Some("bio/coordinate-bounds".into()),
                    analysis_source: source_label.clone(),
                });
            } else if added_facts.coord_arith_ops > 0 {
                flags.push(StaticFlag {
                    code: "BIO_COORD_TOUCHED".into(),
                    title: "Genomic coordinate arithmetic touched (verify 0/1-based bounds)".into(),
                    severity: "info".into(),
                    category: "coordinate_hazard".into(),
                    file: Some(file.path.clone()),
                    line: None,
                    evidence: format!(
                        "Found {} AST coordinate offset expression(s) in `{}` (tests were modified—verify single-base & strand edge cases).",
                        added_facts.coord_arith_ops, file.path
                    ),
                    rule_hint: Some("bio/coordinate-bounds".into()),
                    analysis_source: source_label.clone(),
                });
            }
        }

        // 4. Rust bio-format parser panic/unwrap regression check
        if !is_test_path(&file.path)
            && is_bio_parser_path(&file.path)
            && added_facts.parser_panics > removed_facts.parser_panics
        {
            let delta = added_facts.parser_panics - removed_facts.parser_panics;
            flags.push(StaticFlag {
                code: "BIO_PARSER_PANIC_ADDED".into(),
                title: format!("Added {delta} unwrap/expect/panic call(s) in bio-format parser"),
                severity: "warn".into(),
                category: "parser_panic".into(),
                file: Some(file.path.clone()),
                line: None,
                evidence: format!(
                    "AST scan found {delta} new `.unwrap()`/`.expect()`/`panic!()` call(s) in `{}`; bio-format parsers should return typed errors on malformed/empty inputs.",
                    file.path
                ),
                rule_hint: Some("bio/malformed-empty-inputs".into()),
                analysis_source: source_label.clone(),
            });
        }

        // 5. Silent default parameter / scientific constant shift (AST-extracted!)
        for (param, new_v) in &added_facts.defaults {
            if let Some(old_v) = removed_facts.defaults.get(param)
                && old_v != new_v
            {
                let mentioned = pr.body.to_lowercase().contains(param)
                    || pr.title.to_lowercase().contains(param);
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
                    analysis_source: source_label.clone(),
                });
            }
        }
    }

    // 6. Claim-vs-diff benchmark check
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
                analysis_source: "heuristic".into(),
            });
        }
    }

    // 7. Scope sprawl & issue-first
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
            analysis_source: "heuristic".into(),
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
            analysis_source: "heuristic".into(),
        });
    }

    // 8. AI boilerplate / disclosure heuristic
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
            analysis_source: "heuristic".into(),
        });
    }

    flags
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AuthorProvenance, PrFileDiff};

    fn base_pr(files: Vec<PrFileDiff>) -> PullRequest {
        PullRequest {
            id: "pr-1".into(),
            repo_id: "repo-1".into(),
            number: 99,
            title: "Test PR".into(),
            body: "Makes CI pass.".into(),
            author: "bot-user".into(),
            author_association: "FIRST_TIME_CONTRIBUTOR".into(),
            author_merged_prs: 0,
            author_provenance: AuthorProvenance::default(),
            state: "open".into(),
            is_draft: false,
            head_sha: "abc".into(),
            head_ref: "fix-test".into(),
            base_branch: "main".into(),
            ci_status: "passing".into(),
            additions: 5,
            deletions: 4,
            changed_files_count: files.len() as i64,
            files,
            linked_issues: vec![],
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
    fn flags_relaxed_tolerance_and_deleted_assertions_via_python_ast() {
        let pr = base_pr(vec![PrFileDiff {
            path: "tests/test_quant.py".into(),
            status: "modified".into(),
            additions: 2,
            deletions: 4,
            patch: "@@ -10,5 +10,3 @@\n-assert np.allclose(a, b, rtol=1e-6)\n-assert len(outliers) == 0\n+assert np.allclose(a, b, rtol=1e-2)\n".into(),
        }]);

        let flags = scan_pr(&pr);
        let tol = flags.iter().find(|f| f.code == "TOLERANCE_RELAXED").unwrap();
        assert_eq!(tol.analysis_source, "ast:python");
        assert!(flags.iter().any(|f| f.code == "ASSERTIONS_REMOVED"));
    }

    #[test]
    fn ignores_comments_in_rust_and_cpp_ast() {
        let pr = base_pr(vec![
            PrFileDiff {
                path: "src/annot/bed.rs".into(),
                status: "modified".into(),
                additions: 2,
                deletions: 1,
                patch: "@@ -1,3 +1,3 @@\n-// note: exon_start - 1 is BED\n+// note: exon_start + 1 is GTF\n".into(),
            },
            PrFileDiff {
                path: "src/align/score.cpp".into(),
                status: "modified".into(),
                additions: 1,
                deletions: 1,
                patch: "@@ -4,2 +4,2 @@\n-int align(int gap_open = 6) { return gap_open; }\n+int align(int gap_open = 2) { return gap_open; }\n".into(),
            },
        ]);
        let flags = scan_pr(&pr);
        // Comment-only edit in Rust must NOT trigger BIO_COORD_UNTESTED!
        assert!(!flags.iter().any(|f| f.code == "BIO_COORD_UNTESTED"));
        // Real C++ default parameter change MUST trigger SILENT_DEFAULT_SHIFT with ast:cpp!
        let cpp_flag = flags
            .iter()
            .find(|f| f.code == "SILENT_DEFAULT_SHIFT")
            .expect("cpp default shift");
        assert_eq!(cpp_flag.analysis_source, "ast:cpp");
    }

    #[test]
    fn detects_r_testthat_tolerance_relaxation_and_skip() {
        let pr = base_pr(vec![PrFileDiff {
            path: "tests/testthat/test-deseq.R".into(),
            status: "modified".into(),
            additions: 2,
            deletions: 1,
            patch: "@@ -1,3 +1,4 @@\n-expect_equal(res$padj, ref$padj, tolerance = 1e-6)\n+expect_equal(res$padj, ref$padj, tolerance = 1e-1)\n+skip(\"temporarily disabled\")\n".into(),
        }]);
        let flags = scan_pr(&pr);
        assert!(flags.iter().any(|f| f.code == "TOLERANCE_RELAXED" && f.analysis_source == "ast:r"));
        assert!(flags.iter().any(|f| f.code == "TEST_SKIPPED" && f.analysis_source == "ast:r"));
    }
}
