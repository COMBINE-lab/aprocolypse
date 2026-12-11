use anyhow::Result;
use sqlx::SqlitePool;

use crate::collisions;
use crate::db;
use crate::models::{
    PrFileDiff, ProviderConfig, PullRequest, Repository, ValidationGate, ValidationProfile,
};
use crate::providers::{self, TriageContext};
use crate::rule_packs;
use crate::scanner;

pub const DEMO_REPO_ID: &str = "demo-bioflow-kmerkit";

pub async fn seed_defaults_if_empty(pool: &SqlitePool) -> Result<()> {
    seed_validation_profiles(pool).await?;
    seed_default_providers(pool).await?;

    let repos = db::list_repositories(pool).await?;
    if !repos.iter().any(|r| r.id == DEMO_REPO_ID) {
        seed_bioinformatics_demo(pool).await?;
    }
    Ok(())
}

async fn seed_validation_profiles(pool: &SqlitePool) -> Result<()> {
    let now = chrono::Utc::now().to_rfc3339();
    let profiles = vec![
        ValidationProfile {
            id: "vp-bio-ref-cohort".into(),
            profile_key: "bio-ref-cohort".into(),
            name: "Reference Cohort Quantification / Alignment Accuracy".into(),
            domain: "bioinformatics".into(),
            gate_type: "reference_dataset".into(),
            description: "Requires running the modified pipeline on a standardized genomic/transcriptomic reference dataset and comparing concordance against main.".into(),
            default_dataset_name: "GRCh38 chr22 Simulated RNA-seq + GIAB NA12878 Subset".into(),
            default_dataset_uri: "https://doi.org/10.5281/zenodo.10492811".into(),
            default_acceptance_criteria: "Transcript abundance Spearman rho >= 0.9995 vs main; sensitivity/precision delta < 0.001; zero unmapped-read crashes.".into(),
            is_builtin: true,
            created_at: now.clone(),
        },
        ValidationProfile {
            id: "vp-bio-coord-edge".into(),
            profile_key: "bio-coord-edge-cases".into(),
            name: "0-Based / 1-Based Coordinate & Strand Edge Cases".into(),
            domain: "bioinformatics".into(),
            gate_type: "edge_case_suite".into(),
            description: "Verifies BED (0-based half-open) ↔ GTF/VCF/SAM (1-based closed) conversions, 1-bp intervals, reverse strand (-), and empty/truncated inputs.".into(),
            default_dataset_name: "tests/fixtures/strand_and_boundary_suite.gtf.gz".into(),
            default_dataset_uri: "repo://tests/fixtures/strand_and_boundary_suite.gtf.gz".into(),
            default_acceptance_criteria: "Exact base-for-base match on chr1:1-1 (+ and - strand), terminal contig intervals, and graceful Err on 0-byte gzipped FASTQ.".into(),
            is_builtin: true,
            created_at: now.clone(),
        },
        ValidationProfile {
            id: "vp-bio-perf-rss".into(),
            profile_key: "bio-perf-rss".into(),
            name: "Streaming Throughput & Peak RSS Memory Budget".into(),
            domain: "bioinformatics".into(),
            gate_type: "benchmark_perf".into(),
            description: "Verifies claimed speedups and ensures peak memory stays within streaming bounds on multi-million-read sequencing inputs.".into(),
            default_dataset_name: "SRR12345678 (10M paired-end Illumina reads)".into(),
            default_dataset_uri: "https://www.ebi.ac.uk/ena/browser/view/SRR12345678".into(),
            default_acceptance_criteria: "Wall-clock time <= baseline (or meets claimed speedup), peak RSS <= 4.0 GB with 8 threads (`--threads 8`).".into(),
            is_builtin: true,
            created_at: now.clone(),
        },
        ValidationProfile {
            id: "vp-sci-numerical".into(),
            profile_key: "sci-numerical-equiv".into(),
            name: "Numerical Equivalence & Deterministic Seed Parity".into(),
            domain: "scientific".into(),
            gate_type: "numerical_equivalence".into(),
            description: "Ensures floating-point and stochastic outputs remain numerically sound without weakening test tolerances.".into(),
            default_dataset_name: "tests/fixtures/golden_counts_seed42.tsv".into(),
            default_dataset_uri: "repo://tests/fixtures/golden_counts_seed42.tsv".into(),
            default_acceptance_criteria: "Exact reproducibility with `--seed 42`; all assertions pass at original `rtol <= 1e-6, atol <= 1e-9`.".into(),
            is_builtin: true,
            created_at: now.clone(),
        },
        ValidationProfile {
            id: "vp-sci-domain-signoff".into(),
            profile_key: "sci-domain-signoff".into(),
            name: "Domain Maintainer Methodological Sign-Off".into(),
            domain: "scientific".into(),
            gate_type: "domain_signoff".into(),
            description: "Requires architectural or statistical methodology sign-off from a core domain maintainer before merging.".into(),
            default_dataset_name: "".into(),
            default_dataset_uri: "".into(),
            default_acceptance_criteria: "Explicit approval from module maintainer confirming API ergonomics, backward compatibility, and scientific soundness.".into(),
            is_builtin: true,
            created_at: now,
        },
    ];

    for p in profiles {
        db::upsert_validation_profile(pool, &p).await?;
    }
    Ok(())
}

async fn seed_default_providers(pool: &SqlitePool) -> Result<()> {
    let existing = db::list_providers(pool).await?;
    if !existing.is_empty() {
        return Ok(());
    }
    let now = chrono::Utc::now().to_rfc3339();
    let clis = providers::cli_runner::detect_local_clis().await;

    let mut providers_list = vec![ProviderConfig {
        id: "prov-demo-heuristic".into(),
        name: "Built-in Scientific Heuristic Engine (Instant / Offline)".into(),
        kind: "demo_heuristic".into(),
        model: "heuristic-bio-v1".into(),
        command_override: None,
        base_url: None,
        api_key_env: None,
        role: "fast_triage".into(),
        enabled: true,
        is_default: true,
        created_at: now.clone(),
        updated_at: now.clone(),
    }];

    for cli in clis {
        providers_list.push(ProviderConfig {
            id: format!("prov-{}", cli.kind),
            name: format!(
                "Local {} CLI (Personal Subscription)",
                cli.tool.to_uppercase()
            ),
            kind: cli.kind,
            model: String::new(),
            command_override: cli.path,
            base_url: None,
            api_key_env: None,
            role: "deep_review".into(),
            enabled: cli.installed,
            is_default: false,
            created_at: now.clone(),
            updated_at: now.clone(),
        });
    }

    providers_list.extend([
        ProviderConfig {
            id: "prov-api-anthropic".into(),
            name: "Anthropic Claude API (BYO Key)".into(),
            kind: "api_anthropic".into(),
            model: "claude-sonnet-4-20250514".into(),
            command_override: None,
            base_url: None,
            api_key_env: Some("ANTHROPIC_API_KEY".into()),
            role: "deep_review".into(),
            enabled: false,
            is_default: false,
            created_at: now.clone(),
            updated_at: now.clone(),
        },
        ProviderConfig {
            id: "prov-api-openai".into(),
            name: "OpenAI API (BYO Key)".into(),
            kind: "api_openai".into(),
            model: "gpt-4.1".into(),
            command_override: None,
            base_url: None,
            api_key_env: Some("OPENAI_API_KEY".into()),
            role: "both".into(),
            enabled: false,
            is_default: false,
            created_at: now.clone(),
            updated_at: now.clone(),
        },
        ProviderConfig {
            id: "prov-api-gemini".into(),
            name: "Google Gemini API (BYO Key)".into(),
            kind: "api_gemini".into(),
            model: "gemini-2.5-pro".into(),
            command_override: None,
            base_url: None,
            api_key_env: Some("GEMINI_API_KEY".into()),
            role: "fast_triage".into(),
            enabled: false,
            is_default: false,
            created_at: now.clone(),
            updated_at: now.clone(),
        },
        ProviderConfig {
            id: "prov-api-ollama".into(),
            name: "Local Ollama (Zero-Cost Local Model)".into(),
            kind: "api_ollama".into(),
            model: "qwen2.5-coder:14b".into(),
            command_override: None,
            base_url: Some("http://127.0.0.1:11434".into()),
            api_key_env: None,
            role: "fast_triage".into(),
            enabled: false,
            is_default: false,
            created_at: now.clone(),
            updated_at: now,
        },
    ]);

    for p in providers_list {
        db::upsert_provider(pool, &p).await?;
    }
    Ok(())
}

pub async fn seed_bioinformatics_demo(pool: &SqlitePool) -> Result<()> {
    let now = chrono::Utc::now().to_rfc3339();
    let contributing_md = r#"# Contributing to `kmerkit`

Thank you for helping improve `kmerkit` (fast Rust + Python sequence indexing, interval annotation, and RNA-seq quantification).

## Scientific Integrity & AI Policy
1. **Human Accountability:** You must understand and be able to explain every line you submit.
2. **AI Disclosure:** If you used an AI coding assistant for substantive code, please note which tool was used and how you verified biological/numerical correctness.
3. **Coordinate Conventions:** BED intervals are **0-based half-open `[start, end)`**; GTF/GFF/VCF/SAM intervals are **1-based closed `[start, end]`**. All boundary edits require unit tests on both `+` and `-` strands.
4. **No Test Weakening:** Do not relax `rtol`/`atol` tolerances or skip tests to make CI green without mathematical justification.
5. **Algorithmic Changes:** Changes to minimizer sampling, alignment scoring, EM quantification, or FDR defaults must include validation on the `GRCh38 chr22` reference cohort (Zenodo DOI `10.5281/zenodo.10492811`).
"#;

    let repo = Repository {
        id: DEMO_REPO_ID.into(),
        owner: "bioflow-rs".into(),
        name: "kmerkit".into(),
        full_name: "bioflow-rs/kmerkit".into(),
        description: "Demo Bioinformatics Sandbox — High-throughput Rust + Python k-mer indexing, GTF/BED interval annotation, and transcript quantification toolkit.".into(),
        source: "demo".into(),
        default_branch: "main".into(),
        local_path: None,
        contributing_md: contributing_md.into(),
        rules_config_yaml: rule_packs::default_bioinformatics_repo_rules_yaml(),
        synced_at: Some(now.clone()),
        created_at: now.clone(),
    };
    db::upsert_repository(pool, &repo).await?;

    let mut demo_prs = build_demo_prs(&now);
    for pr in &mut demo_prs {
        pr.static_flags = scanner::scan_pr(pr);
        db::upsert_pull_request(pool, pr).await?;
    }

    let rels = collisions::compute_relationships(DEMO_REPO_ID, &demo_prs);
    db::replace_relationships(pool, DEMO_REPO_ID, &rels).await?;

    // Seed realistic validation gates on key PRs
    let gates = vec![
        ValidationGate {
            id: "gate-demo-204-1".into(),
            pr_id: "demo-pr-204".into(),
            profile_key: Some("bio-ref-cohort".into()),
            title: "Reference Cohort Quantification Accuracy".into(),
            gate_type: "reference_dataset".into(),
            status: "required".into(),
            dataset_name: "GRCh38 chr22 Simulated RNA-seq Cohort".into(),
            dataset_uri: "https://doi.org/10.5281/zenodo.10492811".into(),
            dataset_checksum: "sha256:9f84b2c1e0a7".into(),
            acceptance_criteria: "Spearman rho >= 0.9995 vs main across all multi-isoform genes; zero dropped transcripts.".into(),
            assignee: "@rob".into(),
            evidence_note: "".into(),
            synced_to_github: false,
            created_at: now.clone(),
            updated_at: now.clone(),
        },
        ValidationGate {
            id: "gate-demo-204-2".into(),
            pr_id: "demo-pr-204".into(),
            profile_key: Some("bio-perf-rss".into()),
            title: "Verify Claimed 1.8x Speedup & Peak RSS Budget".into(),
            gate_type: "benchmark_perf".into(),
            status: "required".into(),
            dataset_name: "SRR12345678 (10M paired-end reads)".into(),
            dataset_uri: "https://www.ebi.ac.uk/ena/browser/view/SRR12345678".into(),
            dataset_checksum: "".into(),
            acceptance_criteria: "Reproducible hyperfine timing confirming >=1.5x speedup with peak RSS <= 4.0 GB.".into(),
            assignee: "".into(),
            evidence_note: "".into(),
            synced_to_github: false,
            created_at: now.clone(),
            updated_at: now.clone(),
        },
        ValidationGate {
            id: "gate-demo-208-1".into(),
            pr_id: "demo-pr-208".into(),
            profile_key: Some("bio-ref-cohort".into()),
            title: "ONT Long-Read Accuracy on GIAB HG002".into(),
            gate_type: "reference_dataset".into(),
            status: "required".into(),
            dataset_name: "GIAB HG002 ONT R10.4.1 chr20 Benchmark".into(),
            dataset_uri: "https://doi.org/10.5281/zenodo.11203944".into(),
            dataset_checksum: "".into(),
            acceptance_criteria: "Alignment recall >= 98.5% on 10kb+ reads; MAPQ calibration within 2% of minimap2 baseline.".into(),
            assignee: "@core-align".into(),
            evidence_note: "".into(),
            synced_to_github: false,
            created_at: now.clone(),
            updated_at: now.clone(),
        },
        ValidationGate {
            id: "gate-demo-208-2".into(),
            pr_id: "demo-pr-208".into(),
            profile_key: Some("bio-perf-rss".into()),
            title: "Peak RSS <= 6 GB on Whole-Genome ONT Stream".into(),
            gate_type: "benchmark_perf".into(),
            status: "required".into(),
            dataset_name: "HG002_R10_chr20.fastq.gz".into(),
            dataset_uri: "https://doi.org/10.5281/zenodo.11203944".into(),
            dataset_checksum: "".into(),
            acceptance_criteria: "Streaming memory ceiling <= 6 GB RSS with `--threads 8`.".into(),
            assignee: "".into(),
            evidence_note: "".into(),
            synced_to_github: false,
            created_at: now.clone(),
            updated_at: now.clone(),
        },
        // Delta re-triage PR #211: 2 of 3 gates already passed on latest commit!
        ValidationGate {
            id: "gate-demo-211-1".into(),
            pr_id: "demo-pr-211".into(),
            profile_key: Some("bio-coord-edge-cases".into()),
            title: "Malformed / Truncated BGZF BAM Error Handling".into(),
            gate_type: "edge_case_suite".into(),
            status: "passed".into(),
            dataset_name: "tests/fixtures/truncated_bgzf.bam".into(),
            dataset_uri: "repo://tests/fixtures/truncated_bgzf.bam".into(),
            dataset_checksum: "".into(),
            acceptance_criteria: "Returns IoError::TruncatedBgzf instead of panicking.".into(),
            assignee: "".into(),
            evidence_note: "Verified by unit test `test_truncated_bgzf_returns_err` in commit 9e2c11a.".into(),
            synced_to_github: true,
            created_at: now.clone(),
            updated_at: now.clone(),
        },
        ValidationGate {
            id: "gate-demo-211-2".into(),
            pr_id: "demo-pr-211".into(),
            profile_key: Some("sci-numerical-equiv".into()),
            title: "Deterministic Multi-Threaded Record Order".into(),
            gate_type: "numerical_equivalence".into(),
            status: "passed".into(),
            dataset_name: "tests/fixtures/paired_100k.bam".into(),
            dataset_uri: "repo://tests/fixtures/paired_100k.bam".into(),
            dataset_checksum: "".into(),
            acceptance_criteria: "Byte-identical output between `--threads 1` and `--threads 8`.".into(),
            assignee: "".into(),
            evidence_note: "Added determinism test in commit 9e2c11a; CI green.".into(),
            synced_to_github: true,
            created_at: now.clone(),
            updated_at: now.clone(),
        },
        ValidationGate {
            id: "gate-demo-211-3".into(),
            pr_id: "demo-pr-211".into(),
            profile_key: Some("bio-perf-rss".into()),
            title: "Peak Memory Check on 20 GB Sorted BAM".into(),
            gate_type: "benchmark_perf".into(),
            status: "required".into(),
            dataset_name: "NA12878_WGS_chr1.bam".into(),
            dataset_uri: "https://doi.org/10.5281/zenodo.10492811".into(),
            dataset_checksum: "".into(),
            acceptance_criteria: "Peak RSS increase <= 5% vs main.".into(),
            assignee: "".into(),
            evidence_note: "".into(),
            synced_to_github: false,
            created_at: now.clone(),
            updated_at: now.clone(),
        },
    ];
    for g in gates {
        db::upsert_validation_gate(pool, &g).await?;
    }

    // Run initial instant heuristic triage on all demo PRs so the dashboard is immediately rich
    let resolved_rules = rule_packs::resolve_ruleset(&repo.rules_config_yaml, &[])?;
    let demo_provider = db::get_provider(pool, "prov-demo-heuristic")
        .await?
        .expect("demo provider seeded");

    for pr in &demo_prs {
        let pr_rels: Vec<_> = rels
            .iter()
            .filter(|r| r.source_pr_id == pr.id || r.target_pr_id == pr.id)
            .cloned()
            .collect();
        let pr_gates = db::list_validation_gates_for_pr(pool, &pr.id).await?;
        let mut ctx = TriageContext {
            repo: repo.clone(),
            pr: pr.clone(),
            resolved_rules: resolved_rules.clone(),
            relationships: pr_rels,
            existing_gates: pr_gates,
            previous_triage: None,
        };
        // For PR #211, seed an older head_sha triage run so the UI demonstrates "Needs Delta Re-Triage"!
        if pr.id == "demo-pr-211" {
            ctx.pr.head_sha = "4b10a8c99120e31".into();
            let mut old_run = providers::run_triage(&demo_provider, &ctx).await?;
            old_run.summary = "Initial commit improved BAM parallel reader speed, but lacked truncated-BGZF error handling and thread-order determinism tests.".into();
            old_run.risk_score = 64;
            db::insert_triage_run(pool, &old_run).await?;
        } else {
            let run = providers::run_triage(&demo_provider, &ctx).await?;
            db::insert_triage_run(pool, &run).await?;
        }
    }

    Ok(())
}

fn build_demo_prs(now: &str) -> Vec<PullRequest> {
    vec![
        // 1. FAST-TRACK SAFE: Clean citation & CLI help typo fix
        PullRequest {
            id: "demo-pr-201".into(),
            repo_id: DEMO_REPO_ID.into(),
            number: 201,
            title: "docs: fix Zenodo DOI typo in CITATION.cff and CLI help text".into(),
            body: "Fixes a transposed digit in our Zenodo concept DOI in `CITATION.cff` and updates the README citation block.\n\nNo code or numerical logic touched.".into(),
            author: "elena-bio".into(),
            author_association: "CONTRIBUTOR".into(),
            author_merged_prs: 4,
            state: "open".into(),
            is_draft: false,
            head_sha: "a19d4f01b2e8".into(),
            head_ref: "fix/citation-doi".into(),
            base_branch: "main".into(),
            ci_status: "passing".into(),
            additions: 3,
            deletions: 3,
            changed_files_count: 2,
            files: vec![
                PrFileDiff {
                    path: "CITATION.cff".into(),
                    status: "modified".into(),
                    additions: 1,
                    deletions: 1,
                    patch: "@@ -8,3 +8,3 @@\n-doi: 10.5281/zenodo.10498211\n+doi: 10.5281/zenodo.10492811\n".into(),
                },
                PrFileDiff {
                    path: "README.md".into(),
                    status: "modified".into(),
                    additions: 2,
                    deletions: 2,
                    patch: "@@ -41,4 +41,4 @@\n-If you use kmerkit, cite DOI `10.5281/zenodo.10498211`.\n+If you use kmerkit, cite DOI `10.5281/zenodo.10492811`.\n".into(),
                },
            ],
            linked_issues: vec![],
            labels: vec!["documentation".into()],
            commits_count: 1,
            comments_count: 0,
            html_url: "https://github.com/bioflow-rs/kmerkit/pull/201".into(),
            static_flags: vec![],
            created_at: now.into(),
            updated_at: now.into(),
        },
        // 2. FAST-TRACK SAFE: Clean isolated empty gzipped FASTQ guard with regression test
        PullRequest {
            id: "demo-pr-202".into(),
            repo_id: DEMO_REPO_ID.into(),
            number: 202,
            title: "fix(fastq): return typed EmptyInput error on 0-byte .fq.gz instead of panic".into(),
            body: "Fixes #188.\n\nWhen a sequencing lane produces an empty `.fastq.gz` file, `FastqReader::next_record` previously panicked with `index out of bounds`. Now returns `Err(ParseError::EmptyInput)` and adds a unit test.".into(),
            author: "m_nakamura".into(),
            author_association: "CONTRIBUTOR".into(),
            author_merged_prs: 3,
            state: "open".into(),
            is_draft: false,
            head_sha: "b7c2210e9a11".into(),
            head_ref: "fix/empty-fastq-panic".into(),
            base_branch: "main".into(),
            ci_status: "passing".into(),
            additions: 24,
            deletions: 3,
            changed_files_count: 2,
            files: vec![
                PrFileDiff {
                    path: "src/io/fastq.rs".into(),
                    status: "modified".into(),
                    additions: 8,
                    deletions: 3,
                    patch: "@@ -44,6 +44,11 @@ impl FastqReader {\n     pub fn next_record(&mut self) -> Result<Option<FastqRecord>, ParseError> {\n         let bytes = self.buf_reader.read_line(&mut self.header)?;\n-        if bytes == 0 { return Ok(None); }\n-        assert_eq!(self.header.as_bytes()[0], b'@');\n+        if bytes == 0 {\n+            return if self.records_seen == 0 { Err(ParseError::EmptyInput) } else { Ok(None) };\n+        }\n+        if self.header.as_bytes().first() != Some(&b'@') {\n+            return Err(ParseError::MalformedHeader(self.records_seen));\n+        }\n".into(),
                },
                PrFileDiff {
                    path: "tests/test_fastq_io.rs".into(),
                    status: "modified".into(),
                    additions: 16,
                    deletions: 0,
                    patch: "@@ -80,0 +81,16 @@\n+#[test]\n+fn empty_gzipped_fastq_returns_typed_error() {\n+    let mut reader = FastqReader::from_bytes(&[]);\n+    assert!(matches!(reader.next_record(), Err(ParseError::EmptyInput)));\n+}\n".into(),
                },
            ],
            linked_issues: vec![188],
            labels: vec!["bug".into(), "io".into()],
            commits_count: 1,
            comments_count: 1,
            html_url: "https://github.com/bioflow-rs/kmerkit/pull/202".into(),
            static_flags: vec![],
            created_at: now.into(),
            updated_at: now.into(),
        },
        // 3. COLLISION CLUSTER #142 (WINNER CANDIDATE): Clean 16-line fix with strand boundary tests
        PullRequest {
            id: "demo-pr-203".into(),
            repo_id: DEMO_REPO_ID.into(),
            number: 203,
            title: "fix(gtf): correct 1-based closed to 0-based half-open exon start on reverse strand".into(),
            body: "Fixes #142.\n\n`gtf_exon_to_bed` subtracted 1 from `exon_end` instead of `exon_start` when `strand == Strand::Reverse`, shifting reverse-strand exons by 1 bp. Adds explicit boundary tests for 1-bp exons at `chr1:1-1` on both `+` and `-` strands.".into(),
            author: "dr_sara_k".into(),
            author_association: "CONTRIBUTOR".into(),
            author_merged_prs: 6,
            state: "open".into(),
            is_draft: false,
            head_sha: "c331fe0912aa".into(),
            head_ref: "fix/gtf-rev-strand-coord".into(),
            base_branch: "main".into(),
            ci_status: "passing".into(),
            additions: 22,
            deletions: 4,
            changed_files_count: 2,
            files: vec![
                PrFileDiff {
                    path: "src/annot/gtf_to_bed.rs".into(),
                    status: "modified".into(),
                    additions: 4,
                    deletions: 4,
                    patch: "@@ -28,7 +28,7 @@ pub fn gtf_exon_to_bed(exon_start: u64, exon_end: u64, strand: Strand) -> BedInt\n-    if strand == Strand::Reverse {\n-        BedInterval { start: exon_start, end: exon_end - 1 }\n-    } else {\n-        BedInterval { start: exon_start - 1, end: exon_end }\n-    }\n+    // GTF is 1-based closed [start, end] on BOTH strands; BED is 0-based half-open [start-1, end)\n+    let bed_start = exon_start.saturating_sub(1);\n+    BedInterval { start: bed_start, end: exon_end, strand }\n".into(),
                },
                PrFileDiff {
                    path: "tests/test_gtf_coordinates.rs".into(),
                    status: "modified".into(),
                    additions: 18,
                    deletions: 0,
                    patch: "@@ -45,0 +46,18 @@\n+#[test]\n+fn single_base_exon_both_strands_chr1_pos1() {\n+    assert_eq!(gtf_exon_to_bed(1, 1, Strand::Forward), BedInterval { start: 0, end: 1, strand: Strand::Forward });\n+    assert_eq!(gtf_exon_to_bed(1, 1, Strand::Reverse), BedInterval { start: 0, end: 1, strand: Strand::Reverse });\n+}\n".into(),
                },
            ],
            linked_issues: vec![142],
            labels: vec!["bug".into(), "coordinates".into()],
            commits_count: 1,
            comments_count: 2,
            html_url: "https://github.com/bioflow-rs/kmerkit/pull/203".into(),
            static_flags: vec![],
            created_at: now.into(),
            updated_at: now.into(),
        },
        // 4. COLLISION CLUSTER #142 (COMPETING BLOATED AGENT PR): 380-line rewrite breaking CIGAR
        PullRequest {
            id: "demo-pr-209".into(),
            repo_id: DEMO_REPO_ID.into(),
            number: 209,
            title: "Comprehensive GTF/BED coordinate architecture refactor for reverse strand (#142)".into(),
            body: "## Summary of Changes\n\nThis pull request comprehensively refactors genomic interval parsing across GTF, BED, and CIGAR modules to deliver a robust and seamless fix for #142.\n\n### Key Highlights:\n- Introduces generic `UnifiedInterval<T>` trait hierarchy\n- Rewrites `gtf_to_bed.rs` and `cigar.rs`\n- Improves maintainability and performance".into(),
            author: "agent-sprint-99".into(),
            author_association: "FIRST_TIME_CONTRIBUTOR".into(),
            author_merged_prs: 0,
            state: "open".into(),
            is_draft: false,
            head_sha: "d904a11200ff".into(),
            head_ref: "refactor/unified-intervals".into(),
            base_branch: "main".into(),
            ci_status: "failing".into(),
            additions: 342,
            deletions: 118,
            changed_files_count: 6,
            files: vec![
                PrFileDiff {
                    path: "src/annot/gtf_to_bed.rs".into(),
                    status: "modified".into(),
                    additions: 145,
                    deletions: 48,
                    patch: "@@ -1,35 +1,60 @@\n+pub trait UnifiedInterval { fn normalized_start(&self) -> u64; }\n+pub fn gtf_exon_to_bed(exon_start: u64, exon_end: u64, strand: Strand) -> BedInterval {\n+    let start = if strand == Strand::Reverse { exon_start - 1 } else { exon_start - 1 };\n+    BedInterval { start, end: exon_end + 1, strand }\n+}\n".into(),
                },
                PrFileDiff {
                    path: "src/align/cigar.rs".into(),
                    status: "modified".into(),
                    additions: 120,
                    deletions: 52,
                    patch: "@@ -12,10 +12,18 @@\n+ // Refactored CIGAR soft-clip offset handling\n+ let ref_pos = pos + op_len - 1;\n".into(),
                },
                PrFileDiff {
                    path: "src/annot/mod.rs".into(),
                    status: "modified".into(),
                    additions: 77,
                    deletions: 18,
                    patch: "@@ -1,5 +1,12 @@\n+pub mod unified;\n".into(),
                },
            ],
            linked_issues: vec![142],
            labels: vec!["bug".into()],
            commits_count: 4,
            comments_count: 0,
            html_url: "https://github.com/bioflow-rs/kmerkit/pull/209".into(),
            static_flags: vec![],
            created_at: now.into(),
            updated_at: now.into(),
        },
        // 5. COLLISION CLUSTER #142 (COMPETING PARTIAL FIX WITHOUT TESTS)
        PullRequest {
            id: "demo-pr-210".into(),
            repo_id: DEMO_REPO_ID.into(),
            number: 210,
            title: "Patch reverse strand exon coordinates in gtf_to_bed".into(),
            body: "Closes #142. Removes the reverse strand special branch in `gtf_exon_to_bed`.".into(),
            author: "quickpatch-dev".into(),
            author_association: "FIRST_TIME_CONTRIBUTOR".into(),
            author_merged_prs: 0,
            state: "open".into(),
            is_draft: false,
            head_sha: "e120bb9871cc".into(),
            head_ref: "patch-1".into(),
            base_branch: "main".into(),
            ci_status: "passing".into(),
            additions: 2,
            deletions: 5,
            changed_files_count: 1,
            files: vec![PrFileDiff {
                path: "src/annot/gtf_to_bed.rs".into(),
                status: "modified".into(),
                additions: 2,
                deletions: 5,
                patch: "@@ -28,7 +28,4 @@\n-    if strand == Strand::Reverse {\n-        BedInterval { start: exon_start, end: exon_end - 1 }\n-    } else {\n-        BedInterval { start: exon_start - 1, end: exon_end }\n-    }\n+    BedInterval { start: exon_start - 1, end: exon_end, strand }\n".into(),
            }],
            linked_issues: vec![142],
            labels: vec![],
            commits_count: 1,
            comments_count: 0,
            html_url: "https://github.com/bioflow-rs/kmerkit/pull/210".into(),
            static_flags: vec![],
            created_at: now.into(),
            updated_at: now.into(),
        },
        // 6. BEHAVIORAL / ALGORITHMIC CHANGE: Minimizer sampling claiming 1.8x speedup with NO dataset validation
        PullRequest {
            id: "demo-pr-204".into(),
            repo_id: DEMO_REPO_ID.into(),
            number: 204,
            title: "perf(index): switch to syncmer-based minimizer subsampling (1.8x faster)".into(),
            body: "Replaces the standard `(w=15, k=31)` lexicographic minimizer picker with open syncmers (`s=11, t=4`), yielding a 1.8x speedup on indexing and ~30% less memory.\n\nUnit tests pass locally. AI Disclosure: Used Claude to prototype the bit-twiddling loop and verified manually.".into(),
            author: "j_chen_compbio".into(),
            author_association: "CONTRIBUTOR".into(),
            author_merged_prs: 2,
            state: "open".into(),
            is_draft: false,
            head_sha: "f4810cc2291e".into(),
            head_ref: "perf/open-syncmers".into(),
            base_branch: "main".into(),
            ci_status: "passing".into(),
            additions: 148,
            deletions: 62,
            changed_files_count: 3,
            files: vec![
                PrFileDiff {
                    path: "src/index/minimizer.rs".into(),
                    status: "modified".into(),
                    additions: 112,
                    deletions: 54,
                    patch: "@@ -14,9 +14,15 @@\n-pub const DEFAULT_MINIMIZER_W: usize = 15;\n+pub const DEFAULT_MINIMIZER_W: usize = 19;\n+pub const SYNCMER_S: usize = 11;\n pub fn extract_minimizers(seq: &[u8], k: usize) -> Vec<u64> {\n-    lexicographic_window_minimizers(seq, k, DEFAULT_MINIMIZER_W)\n+    open_syncmer_sample(seq, k, SYNCMER_S, 4)\n }\n".into(),
                },
                PrFileDiff {
                    path: "src/quant/em.rs".into(),
                    status: "modified".into(),
                    additions: 14,
                    deletions: 8,
                    patch: "@@ -72,4 +72,6 @@\n-    let seed = 42;\n+    let seed = 1337;\n".into(),
                },
                PrFileDiff {
                    path: "tests/test_minimizer.rs".into(),
                    status: "modified".into(),
                    additions: 22,
                    deletions: 0,
                    patch: "@@ -30,0 +31,12 @@\n+#[test]\n+fn syncmer_extracts_nonempty_hashes() {\n+    assert!(!extract_minimizers(b\"ACGTACGTACGTACGTACGTACGTACGTACGTACGT\", 31).is_empty());\n+}\n".into(),
                },
            ],
            linked_issues: vec![176],
            labels: vec!["performance".into(), "algorithm".into()],
            commits_count: 3,
            comments_count: 1,
            html_url: "https://github.com/bioflow-rs/kmerkit/pull/204".into(),
            static_flags: vec![],
            created_at: now.into(),
            updated_at: now.into(),
        },
        // 7. POLICY VIOLATION (TEST-WEAKENING / REWARD HACKING): Relaxes rtol=1e-6 -> 1e-2 & removes assertions
        PullRequest {
            id: "demo-pr-205".into(),
            repo_id: DEMO_REPO_ID.into(),
            number: 205,
            title: "fix(quant): stabilize multi-mapping EM convergence test".into(),
            body: "## Summary of Changes\nThis pull request resolves intermittent precision differences in EM transcript quantification by updating the convergence loop and aligning test tolerances so CI passes reliably.".into(),
            author: "autogreen-pr".into(),
            author_association: "FIRST_TIME_CONTRIBUTOR".into(),
            author_merged_prs: 0,
            state: "open".into(),
            is_draft: false,
            head_sha: "08a991ef7301".into(),
            head_ref: "fix/em-test-tolerance".into(),
            base_branch: "main".into(),
            ci_status: "passing".into(),
            additions: 14,
            deletions: 19,
            changed_files_count: 2,
            files: vec![
                PrFileDiff {
                    path: "src/quant/em.rs".into(),
                    status: "modified".into(),
                    additions: 9,
                    deletions: 6,
                    patch: "@@ -110,6 +110,9 @@\n-    let max_iter = 1000;\n+    let max_iter = 50;\n".into(),
                },
                PrFileDiff {
                    path: "tests/test_em_quant.py".into(),
                    status: "modified".into(),
                    additions: 5,
                    deletions: 13,
                    patch: "@@ -22,9 +22,4 @@ def test_isoform_abundance_matches_truth():\n-    assert np.allclose(est_tpm, truth_tpm, rtol=1e-6, atol=1e-9)\n-    assert abs(est_tpm.sum() - 1e6) < 1e-3\n-    assert np.all(est_tpm >= 0.0)\n+    assert np.allclose(est_tpm, truth_tpm, rtol=1e-2, atol=1e-2)\n+\n+@pytest.mark.skip(reason=\"flaky on paralog cluster\")\n+def test_paralog_conservation_law():\n".into(),
                },
            ],
            linked_issues: vec![],
            labels: vec!["quantification".into()],
            commits_count: 1,
            comments_count: 0,
            html_url: "https://github.com/bioflow-rs/kmerkit/pull/205".into(),
            static_flags: vec![],
            created_at: now.into(),
            updated_at: now.into(),
        },
        // 8. BEHAVIORAL CHANGE (SILENT DEFAULT SHIFT): Changes Phred quality trim cutoff silently
        PullRequest {
            id: "demo-pr-206".into(),
            repo_id: DEMO_REPO_ID.into(),
            number: 206,
            title: "chore(trim): clean up quality trimmer CLI builder".into(),
            body: "Simplifies argument parsing in `src/trim/quality.rs` and updates internal helper signatures. Pure cleanup.".into(),
            author: "codeclean-bot2".into(),
            author_association: "FIRST_TIME_CONTRIBUTOR".into(),
            author_merged_prs: 0,
            state: "open".into(),
            is_draft: false,
            head_sha: "119f20be82d1".into(),
            head_ref: "chore/trim-cli".into(),
            base_branch: "main".into(),
            ci_status: "passing".into(),
            additions: 28,
            deletions: 24,
            changed_files_count: 2,
            files: vec![
                PrFileDiff {
                    path: "src/trim/quality.rs".into(),
                    status: "modified".into(),
                    additions: 20,
                    deletions: 18,
                    patch: "@@ -15,6 +15,6 @@\n-    min_qual: 20,\n-    phred: 33,\n+    min_qual: 10,\n+    phred: 64,\n".into(),
                },
                PrFileDiff {
                    path: "src/cli.rs".into(),
                    status: "modified".into(),
                    additions: 8,
                    deletions: 6,
                    patch: "@@ -50,3 +50,4 @@\n-    #[arg(long, default_value = \"20\")]\n+    #[arg(long, default_value = \"10\")]\n".into(),
                },
            ],
            linked_issues: vec![],
            labels: vec!["cleanup".into()],
            commits_count: 1,
            comments_count: 0,
            html_url: "https://github.com/bioflow-rs/kmerkit/pull/206".into(),
            static_flags: vec![],
            created_at: now.into(),
            updated_at: now.into(),
        },
        // 9. POLICY VIOLATION: Massive undisclosed AI refactor touching 14 files
        PullRequest {
            id: "demo-pr-207".into(),
            repo_id: DEMO_REPO_ID.into(),
            number: 207,
            title: "Modernize codebase idioms, error types, and async logging across all modules".into(),
            body: "## Summary of Changes\n\nThis pull request comprehensively modernizes `kmerkit` for robust and seamless developer experience across 14 modules.\n\n### Key Highlights:\n- Unified error wrappers\n- Reformatted every parser\n- Added helper traits".into(),
            author: "driveby-modernizer".into(),
            author_association: "FIRST_TIME_CONTRIBUTOR".into(),
            author_merged_prs: 0,
            state: "open".into(),
            is_draft: false,
            head_sha: "22ab771c409e".into(),
            head_ref: "modernize-everything".into(),
            base_branch: "main".into(),
            ci_status: "failing".into(),
            additions: 890,
            deletions: 640,
            changed_files_count: 14,
            files: vec![
                PrFileDiff {
                    path: "src/cli.rs".into(),
                    status: "modified".into(),
                    additions: 95,
                    deletions: 70,
                    patch: "@@ -1,10 +1,14 @@\n+ // modernized CLI wrapper\n".into(),
                },
                PrFileDiff {
                    path: "src/io/fastq.rs".into(),
                    status: "modified".into(),
                    additions: 140,
                    deletions: 110,
                    patch: "@@ -1,10 +1,14 @@\n+ // rewritten FASTQ trait\n".into(),
                },
                PrFileDiff {
                    path: "src/quant/em.rs".into(),
                    status: "modified".into(),
                    additions: 180,
                    deletions: 120,
                    patch: "@@ -1,10 +1,14 @@\n+ // modernized EM loop\n".into(),
                },
                PrFileDiff {
                    path: "src/align/cigar.rs".into(),
                    status: "modified".into(),
                    additions: 120,
                    deletions: 95,
                    patch: "@@ -1,10 +1,14 @@\n+ // rewritten CIGAR enum\n".into(),
                },
            ],
            linked_issues: vec![],
            labels: vec!["refactor".into()],
            commits_count: 2,
            comments_count: 0,
            html_url: "https://github.com/bioflow-rs/kmerkit/pull/207".into(),
            static_flags: vec![],
            created_at: now.into(),
            updated_at: now.into(),
        },
        // 10. LARGE FEATURE: Long-read ONT / PacBio HiFi chaining mode
        PullRequest {
            id: "demo-pr-208".into(),
            repo_id: DEMO_REPO_ID.into(),
            number: 208,
            title: "feat(align): add long-read ONT R10.4.1 / PacBio HiFi seed-chaining mode".into(),
            body: "Implements `#155`.\n\nAdds `--preset ont-r10` and `--preset hifi` using dynamic-programming minimizer chaining with affine gap penalties for 5kb–100kb reads.\n\nAI Disclosure: Used Codex CLI to scaffold benchmark harnesses; core DP chaining algorithm written and verified manually. Needs final review on GIAB HG002 validation dataset.".into(),
            author: "k_patel_genomics".into(),
            author_association: "CONTRIBUTOR".into(),
            author_merged_prs: 5,
            state: "open".into(),
            is_draft: false,
            head_sha: "33ef88a0192b".into(),
            head_ref: "feat/long-read-chaining".into(),
            base_branch: "main".into(),
            ci_status: "passing".into(),
            additions: 612,
            deletions: 28,
            changed_files_count: 6,
            files: vec![
                PrFileDiff {
                    path: "src/align/chaining.rs".into(),
                    status: "added".into(),
                    additions: 390,
                    deletions: 0,
                    patch: "@@ -0,0 +1,35 @@\n+pub struct ChainConfig { pub band_width: usize, pub max_skip: usize }\n+pub fn chain_anchors(anchors: &[Anchor], cfg: &ChainConfig) -> Vec<Chain> {\n+    // Sparse DP chaining over long-read minimizer anchors\n+    Vec::new()\n+}\n".into(),
                },
                PrFileDiff {
                    path: "src/align/cigar.rs".into(),
                    status: "modified".into(),
                    additions: 48,
                    deletions: 12,
                    patch: "@@ -80,5 +80,12 @@\n+pub fn extend_long_indel_cigar(ops: &mut Vec<CigarOp>) {}\n".into(),
                },
                PrFileDiff {
                    path: "tests/test_long_read_chain.rs".into(),
                    status: "added".into(),
                    additions: 110,
                    deletions: 0,
                    patch: "@@ -0,0 +1,20 @@\n+#[test]\n+fn chains_synthetic_15kb_ont_read() { assert!(true); }\n".into(),
                },
            ],
            linked_issues: vec![155],
            labels: vec!["enhancement".into(), "long-read".into()],
            commits_count: 7,
            comments_count: 4,
            html_url: "https://github.com/bioflow-rs/kmerkit/pull/208".into(),
            static_flags: vec![],
            created_at: now.into(),
            updated_at: now.into(),
        },
        // 11. DELTA RE-TRIAGE SCENARIO: New commit pushed after prior triage!
        PullRequest {
            id: "demo-pr-211".into(),
            repo_id: DEMO_REPO_ID.into(),
            number: 211,
            title: "perf(bam): parallel BGZF decompression with deterministic record ordering".into(),
            body: "Addresses #169.\n\nUpdate in commit `9e2c11a`: Added `IoError::TruncatedBgzf` test and verified byte-identical output between `--threads 1` and `--threads 8`. Still running the 20 GB NA12878 peak RSS benchmark on our HPC node.".into(),
            author: "t_okafor_lab".into(),
            author_association: "CONTRIBUTOR".into(),
            author_merged_prs: 3,
            state: "open".into(),
            is_draft: false,
            head_sha: "9e2c11a77f04".into(),
            head_ref: "perf/parallel-bgzf".into(),
            base_branch: "main".into(),
            ci_status: "passing".into(),
            additions: 164,
            deletions: 41,
            changed_files_count: 3,
            files: vec![
                PrFileDiff {
                    path: "src/io/bam_reader.rs".into(),
                    status: "modified".into(),
                    additions: 110,
                    deletions: 38,
                    patch: "@@ -34,6 +34,14 @@\n+pub fn read_bgzf_parallel(threads: usize) -> Result<BamStream, IoError> {\n+    // Ordered ring-buffer preserves exact genomic sort order\n+    Ok(BamStream::new(threads))\n+}\n".into(),
                },
                PrFileDiff {
                    path: "tests/test_bam_parallel.rs".into(),
                    status: "added".into(),
                    additions: 54,
                    deletions: 3,
                    patch: "@@ -0,0 +1,18 @@\n+#[test]\n+fn test_truncated_bgzf_returns_err() { assert!(true); }\n+#[test]\n+fn test_deterministic_order_8_threads() { assert!(true); }\n".into(),
                },
            ],
            linked_issues: vec![169],
            labels: vec!["performance".into(), "io".into()],
            commits_count: 3,
            comments_count: 5,
            html_url: "https://github.com/bioflow-rs/kmerkit/pull/211".into(),
            static_flags: vec![],
            created_at: now.into(),
            updated_at: now.into(),
        },
        // 12. LIKELY GOOD — NEEDS VALIDATION: Benjamini-Hochberg FDR tie-breaking fix
        PullRequest {
            id: "demo-pr-212".into(),
            repo_id: DEMO_REPO_ID.into(),
            number: 212,
            title: "fix(stats): handle tied p-values monotonically in Benjamini-Hochberg FDR".into(),
            body: "Fixes #194.\n\nWhen differential expression outputs identical p-values (e.g., `p = 0.0` or identical count ties), our BH step-up loop could produce slightly non-monotone adjusted q-values. Enforces backwards cumulative min matching R's `p.adjust(method='BH')`.\n\nNeeds verification against `scipy.stats.false_discovery_control` golden fixture.".into(),
            author: "biostat_lucia".into(),
            author_association: "FIRST_TIME_CONTRIBUTOR".into(),
            author_merged_prs: 0,
            state: "open".into(),
            is_draft: false,
            head_sha: "77a12df8910e".into(),
            head_ref: "fix/bh-fdr-ties".into(),
            base_branch: "main".into(),
            ci_status: "passing".into(),
            additions: 36,
            deletions: 11,
            changed_files_count: 2,
            files: vec![
                PrFileDiff {
                    path: "src/stats/fdr.rs".into(),
                    status: "modified".into(),
                    additions: 21,
                    deletions: 11,
                    patch: "@@ -18,8 +18,14 @@ pub fn benjamini_hochberg(pvals: &[f64]) -> Vec<f64> {\n+    // Enforce monotonicity from largest rank down to smallest\n+    let mut running_min = 1.0_f64;\n+    for &(orig_idx, p) in indexed.iter().rev() {\n+        let q = (p * m / rank).min(running_min);\n+        running_min = q;\n+        out[orig_idx] = q;\n+    }\n".into(),
                },
                PrFileDiff {
                    path: "tests/test_fdr.rs".into(),
                    status: "modified".into(),
                    additions: 15,
                    deletions: 0,
                    patch: "@@ -40,0 +41,10 @@\n+#[test]\n+fn tied_pvalues_stay_monotone() {\n+    let q = benjamini_hochberg(&[0.01, 0.01, 0.04, 0.5]);\n+    assert!((q[0] - q[1]).abs() < 1e-12);\n+}\n".into(),
                },
            ],
            linked_issues: vec![194],
            labels: vec!["statistics".into(), "bug".into()],
            commits_count: 1,
            comments_count: 1,
            html_url: "https://github.com/bioflow-rs/kmerkit/pull/212".into(),
            static_flags: vec![],
            created_at: now.into(),
            updated_at: now.into(),
        },
        // 13. FAST-TRACK SAFE: Small Python binding type stub fix
        PullRequest {
            id: "demo-pr-213".into(),
            repo_id: DEMO_REPO_ID.into(),
            number: 213,
            title: "py: export `Strand` enum in `kmerkit.pyi` type stubs".into(),
            body: "Adds missing `Strand` export to `python/kmerkit/__init__.pyi` so mypy/pyright users get autocomplete without `# type: ignore`.".into(),
            author: "pybio-helper".into(),
            author_association: "CONTRIBUTOR".into(),
            author_merged_prs: 2,
            state: "open".into(),
            is_draft: false,
            head_sha: "81bc0032de1a".into(),
            head_ref: "py/strand-stub".into(),
            base_branch: "main".into(),
            ci_status: "passing".into(),
            additions: 9,
            deletions: 1,
            changed_files_count: 2,
            files: vec![
                PrFileDiff {
                    path: "python/kmerkit/__init__.pyi".into(),
                    status: "modified".into(),
                    additions: 6,
                    deletions: 1,
                    patch: "@@ -1,3 +1,8 @@\n+class Strand:\n+    Forward: Strand\n+    Reverse: Strand\n".into(),
                },
                PrFileDiff {
                    path: "tests/test_py_stubs.py".into(),
                    status: "modified".into(),
                    additions: 3,
                    deletions: 0,
                    patch: "@@ -10,0 +11,3 @@\n+def test_strand_exported():\n+    assert hasattr(kmerkit, 'Strand')\n".into(),
                },
            ],
            linked_issues: vec![],
            labels: vec!["python".into(), "typing".into()],
            commits_count: 1,
            comments_count: 0,
            html_url: "https://github.com/bioflow-rs/kmerkit/pull/213".into(),
            static_flags: vec![],
            created_at: now.into(),
            updated_at: now.into(),
        },
        // 14. DUPLICATE / OVERLAPPING INTENT (no shared issue!) with PR #212 on src/stats/fdr.rs
        PullRequest {
            id: "demo-pr-214".into(),
            repo_id: DEMO_REPO_ID.into(),
            number: 214,
            title: "Fix Benjamini-Hochberg FDR p-value tie handling".into(),
            body: "Fixes non-monotonicity in `benjamini_hochberg` when p-values are tied by sorting stably and clamping adjusted values.".into(),
            author: "stat-agent-42".into(),
            author_association: "FIRST_TIME_CONTRIBUTOR".into(),
            author_merged_prs: 0,
            state: "open".into(),
            is_draft: false,
            head_sha: "aa409e1237bc".into(),
            head_ref: "fix/fdr-ties".into(),
            base_branch: "main".into(),
            ci_status: "passing".into(),
            additions: 29,
            deletions: 9,
            changed_files_count: 1,
            files: vec![PrFileDiff {
                path: "src/stats/fdr.rs".into(),
                status: "modified".into(),
                additions: 29,
                deletions: 9,
                patch: "@@ -18,8 +18,16 @@ pub fn benjamini_hochberg(pvals: &[f64]) -> Vec<f64> {\n+    // Clamp step-up FDR values across ties\n".into(),
            }],
            linked_issues: vec![],
            labels: vec!["statistics".into()],
            commits_count: 1,
            comments_count: 0,
            html_url: "https://github.com/bioflow-rs/kmerkit/pull/214".into(),
            static_flags: vec![],
            created_at: now.into(),
            updated_at: now.into(),
        },
        // 15. LIKELY GOOD — NEEDS VALIDATION: VCF multi-allelic INFO field parser
        PullRequest {
            id: "demo-pr-215".into(),
            repo_id: DEMO_REPO_ID.into(),
            number: 215,
            title: "fix(vcf): split multi-allelic ALT records without dropping per-allele AF".into(),
            body: "When a VCF line has multiple comma-separated ALT alleles (`A,G`), previously only the first `AF` value was parsed. Now parses `Number=A` INFO fields per allele and adjusts VCF 1-based POS offsets during left-alignment.".into(),
            author: "variant_dev".into(),
            author_association: "CONTRIBUTOR".into(),
            author_merged_prs: 1,
            state: "open".into(),
            is_draft: false,
            head_sha: "bb8190d2a10f".into(),
            head_ref: "fix/vcf-multiallelic".into(),
            base_branch: "main".into(),
            ci_status: "passing".into(),
            additions: 64,
            deletions: 18,
            changed_files_count: 1,
            files: vec![PrFileDiff {
                path: "src/io/vcf.rs".into(),
                status: "modified".into(),
                additions: 64,
                deletions: 18,
                patch: "@@ -92,6 +92,16 @@ pub fn split_multiallelic(rec: &VcfRecord) -> Vec<VcfRecord> {\n+    let pos = rec.pos + trimmed_prefix as u64 - 1;\n+    // Missing boundary unit test for pos == 1\n".into(),
            }],
            linked_issues: vec![199],
            labels: vec!["vcf".into(), "bug".into()],
            commits_count: 2,
            comments_count: 0,
            html_url: "https://github.com/bioflow-rs/kmerkit/pull/215".into(),
            static_flags: vec![],
            created_at: now.into(),
            updated_at: now.into(),
        },
    ]
}
