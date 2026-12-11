import { useEffect, useState } from 'react';
import {
  AlertOctagon,
  BookOpen,
  Bot,
  CheckCircle2,
  Download,
  FileCode2,
  Globe,
  Layers,
  Lock,
  PackagePlus,
  Save,
  ShieldAlert,
  Sparkles,
} from 'lucide-react';
import { api } from '../api';
import type { ProviderConfig, ResolvedRuleset, RuleConflict, RulePack } from '../types';
import { SeverityPill } from './Badges';

const SAMPLE_CUSTOM_PACK = `pack_ref: local:lab-rnaseq-standards
name: Lab RNA-seq Quantification Standards
version: "1.0.0"
description: Shareable lab policy pack for RNA-seq & single-cell quantification pipelines.
domain: bioinformatics
rules:
  - id: lab/strandedness-library-type
    title: Verify Library Strandedness (ISR / ISF / IU)
    description: Changes affecting read orientation or fragment mapping must test both stranded (ISR/ISF) and unstranded (IU) library types.
    severity: blocker
    category: bioinformatics
    check_type: llm
    path_globs: ["src/quant/**", "src/align/**"]
    policy_slot: bio.rnaseq_strandedness
    policy_value: explicit_test_required
    suggested_gate_profile: bio-ref-cohort
    enabled: true
`;

export function RulesStudio({
  repoId,
  activeProvider,
  onRulesChanged,
  onNotify,
}: {
  repoId: string;
  activeProvider: ProviderConfig | null;
  onRulesChanged: (conflictCount: number) => void;
  onNotify: (msg: string, isError?: boolean) => void;
}) {
  const [packs, setPacks] = useState<RulePack[]>([]);
  const [resolved, setResolved] = useState<ResolvedRuleset | null>(null);
  const [yamlText, setYamlText] = useState('');
  const [lockfileJson, setLockfileJson] = useState('');
  const [contributingMd, setContributingMd] = useState('');
  const [semanticConflicts, setSemanticConflicts] = useState<RuleConflict[]>([]);
  const [subTab, setSubTab] = useState<'composer' | 'yaml' | 'lockfile' | 'contributing' | 'import'>('composer');
  const [importYaml, setImportYaml] = useState(SAMPLE_CUSTOM_PACK);
  const [remotePackRef, setRemotePackRef] = useState(
    'github:COMBINE-lab/aprocolypse/examples/rnaseq-community-pack.yaml@main'
  );
  const [busy, setBusy] = useState<string | null>(null);

  async function load() {
    try {
      const [pRes, rRes] = await Promise.all([api.listRulePacks(), api.getRepoRules(repoId)]);
      setPacks(pRes.packs);
      setResolved(rRes.resolved);
      setYamlText(rRes.yaml);
      setLockfileJson(rRes.lockfile_json || '');
      setContributingMd(rRes.contributing_md);
      onRulesChanged(rRes.resolved.conflicts.length);
    } catch (e: unknown) {
      onNotify(e instanceof Error ? e.message : 'Failed to load repo rules', true);
    }
  }

  useEffect(() => {
    setSemanticConflicts([]);
    load();
  }, [repoId]);

  async function saveYaml(nextYaml: string, msg = 'Saved ruleset configuration.') {
    setBusy('save');
    try {
      const res = await api.updateRepoRules(repoId, nextYaml);
      setResolved(res.resolved);
      setYamlText(res.yaml);
      setLockfileJson(res.lockfile_json || '');
      onRulesChanged(res.resolved.conflicts.length);
      onNotify(msg);
    } catch (e: unknown) {
      onNotify(e instanceof Error ? e.message : 'Invalid YAML or save failed', true);
    } finally {
      setBusy(null);
    }
  }

  async function handleSyncRemotePack() {
    if (!remotePackRef.trim()) return;
    setBusy('remote');
    try {
      const res = await api.syncRemoteRulePacks(repoId, remotePackRef.trim());
      if (res.errors.length > 0) {
        onNotify(res.errors.join('; '), true);
      } else {
        await load();
        onNotify(
          `Fetched & pinned remote pack "${remotePackRef.trim()}" into rules.lock.json.`
        );
      }
    } catch (e: unknown) {
      onNotify(e instanceof Error ? e.message : 'Remote pack fetch failed', true);
    } finally {
      setBusy(null);
    }
  }

  function downloadLockfile() {
    const blob = new Blob([lockfileJson], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = 'rules.lock.json';
    a.click();
    URL.revokeObjectURL(url);
  }

  function togglePack(packRef: string) {
    if (!resolved) return;
    const current = new Set(resolved.config.extends);
    if (current.has(packRef)) {
      current.delete(packRef);
    } else {
      current.add(packRef);
    }
    const nextExtends = Array.from(current);
    const updatedYaml = rebuildYaml(resolved, { extends: nextExtends });
    saveYaml(
      updatedYaml,
      current.has(packRef)
        ? `Enabled pack "${packRef}" — ran conflict analyzer.`
        : `Removed pack "${packRef}".`
    );
  }

  function disableRule(ruleId: string) {
    if (!resolved) return;
    const nextDisable = Array.from(new Set([...resolved.config.disable, ruleId]));
    const updatedYaml = rebuildYaml(resolved, { disable: nextDisable });
    saveYaml(updatedYaml, `Disabled rule "${ruleId}" to resolve conflict.`);
  }

  function enableRule(ruleId: string) {
    if (!resolved) return;
    const nextDisable = resolved.config.disable.filter((id) => id !== ruleId);
    const updatedYaml = rebuildYaml(resolved, { disable: nextDisable });
    saveYaml(updatedYaml, `Re-enabled rule "${ruleId}".`);
  }

  async function handleSemanticLint() {
    setBusy('lint');
    try {
      const res = await api.lintRepoRules(repoId, activeProvider?.id);
      setSemanticConflicts(res.semantic_conflicts);
      onNotify(
        res.semantic_conflicts.length === 0
          ? `Semantic rule-linter (${res.provider}) found 0 prose contradictions.`
          : `Semantic rule-linter flagged ${res.semantic_conflicts.length} potential tension(s).`
      );
    } catch (e: unknown) {
      onNotify(e instanceof Error ? e.message : 'Semantic lint failed', true);
    } finally {
      setBusy(null);
    }
  }

  async function handleImportPack() {
    setBusy('import');
    try {
      const pack = await api.importRulePack(importYaml);
      await load();
      onNotify(`Imported shareable rule pack "${pack.pack_ref}" (hash ${pack.content_hash}).`);
      setSubTab('composer');
    } catch (e: unknown) {
      onNotify(e instanceof Error ? e.message : 'Failed to import pack', true);
    } finally {
      setBusy(null);
    }
  }

  function downloadYaml() {
    const blob = new Blob([yamlText], { type: 'text/yaml' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = 'rules.yaml';
    a.click();
    URL.revokeObjectURL(url);
  }

  const allConflicts = [...(resolved?.conflicts || []), ...semanticConflicts];

  return (
    <div className="h-full overflow-y-auto p-5 space-y-5 bg-[#0a0f18]">
      {/* Header */}
      <div className="flex items-start justify-between flex-wrap gap-3">
        <div>
          <h2 className="text-base font-semibold text-slate-100 flex items-center gap-2">
            <Layers className="w-4 h-4 text-cyan-400" />
            Composable Rule Packs & Conflict Detector
          </h2>
          <p className="text-xs text-slate-400">
            Compose reusable scientific & bioinformatics packs into `.aprocolypse/rules.yaml` with
            deterministic structural + policy-slot conflict detection and AI semantic rule-linting.
          </p>
        </div>

        <div className="flex items-center gap-2 flex-wrap">
          {resolved && (
            <span className="text-[11px] font-mono px-2.5 py-1 rounded bg-[#111927] border border-slate-800 text-slate-400">
              lock:{resolved.lock_hash}
            </span>
          )}
          <button
            disabled={busy !== null}
            onClick={handleSemanticLint}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md text-xs font-medium bg-violet-500/15 hover:bg-violet-500/25 text-violet-200 border border-violet-500/35 cursor-pointer"
          >
            <Bot className="w-3.5 h-3.5" />
            {busy === 'lint' ? 'Linting...' : 'AI Semantic Rule-Lint (Layer 3)'}
          </button>
          <button
            onClick={downloadYaml}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md text-xs font-medium bg-slate-800 hover:bg-slate-700 text-slate-200 border border-slate-700 cursor-pointer"
          >
            <Download className="w-3.5 h-3.5" />
            Export .aprocolypse/rules.yaml
          </button>
        </div>
      </div>

      {/* Live 3-Layer Conflict Banner */}
      {allConflicts.length > 0 ? (
        <div className="rounded-xl border border-rose-500/40 bg-rose-950/25 p-4 space-y-3">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2 text-sm font-semibold text-rose-200">
              <AlertOctagon className="w-4 h-4 text-rose-400" />
              {allConflicts.length} Rule Conflict(s) Detected Across Composed Packs
            </div>
            <span className="text-[11px] font-mono text-rose-300/80">
              Resolve below to keep agent triage deterministic
            </span>
          </div>
          <div className="space-y-2">
            {allConflicts.map((c) => (
              <div
                key={c.id}
                className="p-3 rounded-lg bg-[#0d1421] border border-rose-500/30 flex items-start justify-between gap-4 text-xs"
              >
                <div className="space-y-1">
                  <div className="flex items-center gap-2 flex-wrap">
                    <SeverityPill severity={c.severity} />
                    <span className="font-mono text-[11px] px-1.5 py-0.5 rounded bg-slate-800 text-cyan-300">
                      layer:{c.layer}
                    </span>
                    {c.policy_slot && (
                      <span className="font-mono text-[11px] px-1.5 py-0.5 rounded bg-amber-500/15 text-amber-300">
                        slot:{c.policy_slot}
                      </span>
                    )}
                    <span className="font-semibold text-slate-100">{c.title}</span>
                  </div>
                  <p className="text-slate-300">{c.detail}</p>
                  <p className="text-slate-400 italic">{c.suggested_resolution}</p>
                </div>

                {c.rule_ids.length >= 2 && (
                  <div className="flex flex-col gap-1.5 shrink-0">
                    <button
                      onClick={() => disableRule(c.rule_ids[0])}
                      className="px-2.5 py-1 rounded bg-slate-800 hover:bg-slate-700 text-slate-200 border border-slate-700 text-[11px] font-mono cursor-pointer"
                    >
                      Keep {c.rule_ids[1]}
                    </button>
                    <button
                      onClick={() => disableRule(c.rule_ids[1])}
                      className="px-2.5 py-1 rounded bg-slate-800 hover:bg-slate-700 text-slate-200 border border-slate-700 text-[11px] font-mono cursor-pointer"
                    >
                      Keep {c.rule_ids[0]}
                    </button>
                  </div>
                )}
              </div>
            ))}
          </div>
        </div>
      ) : (
        <div className="px-4 py-2.5 rounded-lg border border-emerald-500/30 bg-emerald-950/20 text-xs text-emerald-300 flex items-center gap-2">
          <CheckCircle2 className="w-4 h-4 shrink-0" />
          Zero structural or policy-slot conflicts across {resolved?.active_packs.length || 0}{' '}
          composed pack(s). Tip: try toggling{' '}
          <code className="font-mono text-emerald-200">builtin:strict-ai-intake</code> below to see
          live policy-slot conflict detection & 1-click resolution!
        </div>
      )}

      {/* Sub-navigation */}
      <div className="flex items-center gap-1 border-b border-slate-800 pb-2 flex-wrap">
        {(
          [
            { id: 'composer', label: 'Pack Composer & Effective Rules', icon: <Sparkles className="w-3.5 h-3.5" /> },
            { id: 'yaml', label: '.aprocolypse/rules.yaml', icon: <FileCode2 className="w-3.5 h-3.5" /> },
            { id: 'lockfile', label: 'rules.lock.json', icon: <Lock className="w-3.5 h-3.5" /> },
            { id: 'import', label: 'Import / Remote Pack', icon: <PackagePlus className="w-3.5 h-3.5" /> },
            { id: 'contributing', label: 'CONTRIBUTING.md', icon: <BookOpen className="w-3.5 h-3.5" /> },
          ] as const
        ).map((t) => (
          <button
            key={t.id}
            onClick={() => setSubTab(t.id)}
            className={`inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md text-xs font-medium cursor-pointer ${
              subTab === t.id
                ? 'bg-cyan-500/15 text-cyan-200 border border-cyan-500/35'
                : 'text-slate-400 hover:text-slate-200'
            }`}
          >
            {t.icon}
            {t.label}
          </button>
        ))}
      </div>

      {subTab === 'composer' && resolved && (
        <div className="space-y-5">
          {/* Available Packs */}
          <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
            {packs.map((pack) => {
              const enabled = resolved.config.extends.includes(pack.pack_ref);
              return (
                <div
                  key={pack.pack_ref}
                  className={`p-4 rounded-xl border flex flex-col justify-between gap-3 transition ${
                    enabled
                      ? 'bg-[#121d30] border-cyan-500/40'
                      : 'bg-[#0e1523] border-slate-800'
                  }`}
                >
                  <div className="space-y-1.5">
                    <div className="flex items-center justify-between gap-2">
                      <code className="text-[11px] font-mono text-cyan-300">{pack.pack_ref}</code>
                      <span className="text-[10px] font-mono px-1.5 py-0.5 rounded bg-slate-800 text-slate-300">
                        v{pack.version} · {pack.rules.length} rules
                      </span>
                    </div>
                    <h3 className="text-sm font-semibold text-slate-100">{pack.name}</h3>
                    <p className="text-xs text-slate-400 leading-relaxed">{pack.description}</p>
                  </div>
                  <div className="flex items-center justify-between pt-2 border-t border-slate-800/80">
                    <span className="text-[11px] font-mono text-slate-500">
                      sha:{pack.content_hash.slice(0, 8)}
                    </span>
                    <button
                      disabled={busy !== null}
                      onClick={() => togglePack(pack.pack_ref)}
                      className={`px-3 py-1 rounded-md text-xs font-semibold cursor-pointer transition ${
                        enabled
                          ? 'bg-cyan-500/20 text-cyan-200 border border-cyan-500/40 hover:bg-rose-500/20 hover:text-rose-200 hover:border-rose-500/40'
                          : 'bg-slate-800 hover:bg-cyan-500/20 text-slate-200 border border-slate-700'
                      }`}
                    >
                      {enabled ? 'Active (Click to Remove)' : 'Add to Repo'}
                    </button>
                  </div>
                </div>
              );
            })}
          </div>

          {/* Compiled Effective Ruleset Table */}
          <div className="rounded-xl border border-slate-800 bg-[#111927] overflow-hidden">
            <div className="px-4 py-3 border-b border-slate-800 flex items-center justify-between">
              <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-300">
                Compiled Effective Ruleset ({resolved.rules.filter((r) => r.effective_enabled).length}{' '}
                active / {resolved.rules.length} total)
              </h3>
              <span className="text-[11px] font-mono text-slate-400">
                Provenance + typed policy_slot tracking
              </span>
            </div>
            <div className="divide-y divide-slate-800/70">
              {resolved.rules.map((item) => {
                const { rule } = item;
                return (
                  <div
                    key={rule.id}
                    className={`px-4 py-3 flex items-start justify-between gap-4 text-xs ${
                      item.effective_enabled ? '' : 'opacity-50'
                    }`}
                  >
                    <div className="space-y-1 min-w-0">
                      <div className="flex items-center gap-2 flex-wrap">
                        <code className="font-mono text-cyan-300 font-semibold">{rule.id}</code>
                        <span className="font-medium text-slate-100">{rule.title}</span>
                        <SeverityPill severity={rule.severity} />
                        <span className="font-mono text-[10px] px-1.5 py-0.5 rounded bg-slate-800 text-slate-400">
                          from {item.source_pack}
                        </span>
                        {item.overridden_by && (
                          <span className="font-mono text-[10px] px-1.5 py-0.5 rounded bg-amber-500/15 text-amber-300">
                            {item.overridden_by}
                          </span>
                        )}
                      </div>
                      <p className="text-slate-400">{rule.description}</p>
                      <div className="flex items-center gap-3 flex-wrap text-[11px] font-mono text-slate-500">
                        <span>check: {rule.check_type}</span>
                        {rule.policy_slot && (
                          <span className="text-cyan-400/80">
                            slot: {rule.policy_slot} = {rule.policy_value}
                          </span>
                        )}
                        {rule.suggested_gate_profile && (
                          <span className="text-amber-300/80">
                            gate: {rule.suggested_gate_profile}
                          </span>
                        )}
                      </div>
                    </div>
                    <button
                      onClick={() =>
                        item.effective_enabled ? disableRule(rule.id) : enableRule(rule.id)
                      }
                      className={`px-2.5 py-1 rounded text-[11px] font-mono border shrink-0 cursor-pointer ${
                        item.effective_enabled
                          ? 'bg-emerald-500/10 border-emerald-500/30 text-emerald-300 hover:bg-rose-500/15 hover:text-rose-300'
                          : 'bg-slate-800 border-slate-700 text-slate-400 hover:text-slate-200'
                      }`}
                    >
                      {item.effective_enabled ? 'Enabled' : 'Disabled'}
                    </button>
                  </div>
                );
              })}
            </div>
          </div>
        </div>
      )}

      {subTab === 'yaml' && (
        <div className="space-y-3">
          <textarea
            value={yamlText}
            onChange={(e) => setYamlText(e.target.value)}
            rows={20}
            className="w-full p-4 rounded-xl bg-[#0d1421] border border-slate-800 font-mono text-xs text-slate-200 leading-relaxed focus:outline-none focus:border-cyan-500/50"
          />
          <div className="flex justify-end">
            <button
              disabled={busy !== null}
              onClick={() => saveYaml(yamlText)}
              className="inline-flex items-center gap-1.5 px-4 py-2 rounded-md text-xs font-semibold bg-cyan-500 hover:bg-cyan-400 text-slate-950 cursor-pointer"
            >
              <Save className="w-3.5 h-3.5" />
              Validate & Save .aprocolypse/rules.yaml
            </button>
          </div>
        </div>
      )}

      {subTab === 'lockfile' && (
        <div className="space-y-3">
          <div className="flex items-center justify-between flex-wrap gap-2">
            <p className="text-xs text-slate-400">
              Deterministic lockfile pinning resolved commit SHAs and SHA-256 digests for all active
              built-in, local, and remote packs. Commit to{' '}
              <code className="font-mono text-cyan-300">.aprocolypse/rules.lock.json</code>.
            </p>
            <button
              onClick={downloadLockfile}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md text-xs font-semibold bg-cyan-500 hover:bg-cyan-400 text-slate-950 cursor-pointer"
            >
              <Download className="w-3.5 h-3.5" />
              Export rules.lock.json
            </button>
          </div>
          <pre className="p-4 rounded-xl bg-[#0d1421] border border-slate-800 font-mono text-xs text-slate-200 overflow-x-auto leading-relaxed">
            {lockfileJson || '{}'}
          </pre>
        </div>
      )}

      {subTab === 'import' && (
        <div className="space-y-5">
          {/* Remote GitHub / URL pack fetcher */}
          <div className="p-4 rounded-xl border border-cyan-500/35 bg-[#111927] space-y-2.5">
            <div className="flex items-center gap-2 text-xs font-semibold text-cyan-300">
              <Globe className="w-4 h-4" />
              Fetch & Pin Remote Pack (`github:owner/repo/path.yaml@ref` or HTTPS URL)
            </div>
            <p className="text-xs text-slate-400">
              Resolves the exact Git commit SHA on GitHub, computes the SHA-256 digest, caches the
              pack locally, and records the pin in <code className="font-mono">rules.lock.json</code>.
            </p>
            <div className="flex gap-2">
              <input
                value={remotePackRef}
                onChange={(e) => setRemotePackRef(e.target.value)}
                placeholder="github:owner/repo/path/to/pack.yaml@v1.0.0"
                className="flex-1 px-3 py-1.5 rounded-md bg-[#0b101b] border border-slate-700 text-xs font-mono text-slate-100"
              />
              <button
                disabled={busy !== null || !remotePackRef.trim()}
                onClick={handleSyncRemotePack}
                className="px-3.5 py-1.5 rounded-md text-xs font-semibold bg-cyan-500 hover:bg-cyan-400 text-slate-950 disabled:opacity-40 cursor-pointer shrink-0"
              >
                {busy === 'remote' ? 'Resolving...' : 'Fetch & Pin Pack'}
              </button>
            </div>
          </div>

          <div className="space-y-3">
            <p className="text-xs text-slate-400">
              Or paste any portable YAML Rule Pack directly:
            </p>
            <textarea
              value={importYaml}
              onChange={(e) => setImportYaml(e.target.value)}
              rows={16}
              className="w-full p-4 rounded-xl bg-[#0d1421] border border-slate-800 font-mono text-xs text-slate-200 leading-relaxed focus:outline-none focus:border-cyan-500/50"
            />
            <div className="flex justify-end">
              <button
                disabled={busy !== null}
                onClick={handleImportPack}
                className="inline-flex items-center gap-1.5 px-4 py-2 rounded-md text-xs font-semibold bg-cyan-500 hover:bg-cyan-400 text-slate-950 cursor-pointer"
              >
                <PackagePlus className="w-3.5 h-3.5" />
                Import Shareable Pack
              </button>
            </div>
          </div>
        </div>
      )}

      {subTab === 'contributing' && (
        <div className="p-5 rounded-xl border border-slate-800 bg-[#111927]">
          <div className="flex items-center gap-2 text-xs font-semibold text-slate-300 mb-3">
            <ShieldAlert className="w-4 h-4 text-cyan-400" />
            Synced CONTRIBUTING.md (Automatically Included in Agent Context)
          </div>
          <pre className="text-xs text-slate-300 whitespace-pre-wrap leading-relaxed font-mono">
            {contributingMd || 'No CONTRIBUTING.md found in this repository.'}
          </pre>
        </div>
      )}
    </div>
  );
}

/** Clean YAML serializer for toggling packs/disables while preserving overrides & local rules. */
function rebuildYaml(
  resolved: ResolvedRuleset,
  patch: { extends?: string[]; disable?: string[] }
): string {
  const cfg = {
    version: resolved.config.version || '1',
    extends: patch.extends ?? resolved.config.extends,
    exclude_paths: resolved.config.exclude_paths,
    disable: patch.disable ?? resolved.config.disable,
    overrides: resolved.config.overrides,
    rules: resolved.config.rules,
  };
  let out = `version: "${cfg.version}"\n`;
  out += `extends:\n`;
  for (const e of cfg.extends) out += `  - ${e}\n`;
  if (cfg.exclude_paths.length > 0) {
    out += `exclude_paths:\n`;
    for (const ex of cfg.exclude_paths) out += `  - "${ex}"\n`;
  }
  if (cfg.disable.length > 0) {
    out += `disable:\n`;
    for (const d of cfg.disable) out += `  - ${d}\n`;
  }
  if (Object.keys(cfg.overrides || {}).length > 0) {
    out += `overrides:\n`;
    for (const [k, v] of Object.entries(cfg.overrides)) {
      out += `  ${k}:\n`;
      for (const [ok, ov] of Object.entries(v)) {
        out += `    ${ok}: ${JSON.stringify(ov)}\n`;
      }
    }
  }
  return out;
}
