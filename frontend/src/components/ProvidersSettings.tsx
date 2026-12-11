import { useEffect, useState } from 'react';
import {
  Bot,
  CheckCircle2,
  Cpu,
  FolderGit2,
  GitBranch,
  KeyRound,
  RefreshCw,
  RotateCcw,
  Terminal,
  XCircle,
  Zap,
} from 'lucide-react';
import { api } from '../api';
import type { CliDetectionStatus, GithubAuthStatus, ProviderConfig, Repository } from '../types';

export function ProvidersSettings({
  activeRepo,
  providers,
  syncingRepo,
  onSyncRepo,
  onProvidersChanged,
  onRepoSynced,
  onNotify,
}: {
  activeRepo: Repository | null;
  providers: ProviderConfig[];
  syncingRepo: string | null;
  onSyncRepo: (
    owner: string,
    name: string,
    maxPrs: number,
    localPath?: string
  ) => Promise<boolean>;
  onProvidersChanged: (preferProviderId?: string) => void;
  onRepoSynced: (repoId: string) => void | Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}) {
  const [clis, setClis] = useState<CliDetectionStatus[]>([]);
  const [ghAuth, setGhAuth] = useState<GithubAuthStatus | null>(null);
  const [pat, setPat] = useState('');
  const [repoInput, setRepoInput] = useState('');
  const [syncLocalPath, setSyncLocalPath] = useState('');
  const [repoLocalPath, setRepoLocalPath] = useState(activeRepo?.local_path || '');
  const [maxPrs, setMaxPrs] = useState(25);
  const [testingId, setTestingId] = useState<string | null>(null);
  const [testResults, setTestResults] = useState<Record<string, { ok: boolean; message: string }>>(
    {}
  );
  const syncing = syncingRepo !== null;

  useEffect(() => {
    setRepoLocalPath(activeRepo?.local_path || '');
  }, [activeRepo?.id, activeRepo?.local_path]);

  async function refreshSystem() {
    try {
      const [cRes, gRes] = await Promise.all([api.detectClis(), api.getGithubAuth()]);
      setClis(cRes.clis);
      setGhAuth(gRes);
    } catch (e: unknown) {
      onNotify(e instanceof Error ? e.message : 'Failed to inspect local tools', true);
    }
  }

  useEffect(() => {
    refreshSystem();
  }, []);

  async function handleTestProvider(id: string) {
    setTestingId(id);
    try {
      const res = await api.testProvider(id);
      setTestResults((prev) => ({ ...prev, [id]: res }));
      onNotify(res.message, !res.ok);
    } catch (e: unknown) {
      const msg = e instanceof Error ? e.message : 'Test failed';
      setTestResults((prev) => ({ ...prev, [id]: { ok: false, message: msg } }));
      onNotify(msg, true);
    } finally {
      setTestingId(null);
    }
  }

  async function handleUpdateProvider(p: ProviderConfig, patch: Partial<ProviderConfig>) {
    try {
      await api.upsertProvider({ ...p, ...patch });
      onProvidersChanged(patch.is_default ? p.id : undefined);
      onNotify(`Updated provider "${p.name}".`);
    } catch (e: unknown) {
      onNotify(e instanceof Error ? e.message : 'Failed to update provider', true);
    }
  }

  async function handleSavePat() {
    try {
      const status = await api.saveGithubToken(pat);
      setGhAuth(status);
      setPat('');
      onNotify(status.note, !status.authenticated);
    } catch (e: unknown) {
      onNotify(e instanceof Error ? e.message : 'Failed to save PAT', true);
    }
  }

  async function handleSyncRepo() {
    const cleaned = repoInput.trim().replace(/^https?:\/\/github\.com\//, '').replace(/\/$/, '');
    const [owner, name] = cleaned.split('/');
    if (!owner || !name) {
      onNotify('Enter repository as `owner/name` (e.g. `COMBINE-lab/salmon`).', true);
      return;
    }
    const ok = await onSyncRepo(owner, name, maxPrs, syncLocalPath.trim() || undefined);
    if (ok) {
      setRepoInput('');
      setSyncLocalPath('');
    }
  }

  async function handleSaveLocalPath() {
    if (!activeRepo) return;
    try {
      await api.setRepoLocalPath(activeRepo.id, repoLocalPath.trim() || null);
      onProvidersChanged();
      onNotify(
        repoLocalPath.trim()
          ? `Linked local clone "${repoLocalPath.trim()}" for read-only PR worktrees & validation hooks.`
          : 'Cleared local clone path.'
      );
    } catch (e: unknown) {
      onNotify(e instanceof Error ? e.message : 'Failed to save local path', true);
    }
  }

  async function handleResetDemo() {
    try {
      await api.resetDemo();
      onNotify('Reset Bioinformatics Demo Sandbox (`bioflow-rs/kmerkit`).');
      onRepoSynced('demo-bioflow-kmerkit');
    } catch (e: unknown) {
      onNotify(e instanceof Error ? e.message : 'Reset failed', true);
    }
  }

  return (
    <div className="h-full overflow-y-auto p-5 space-y-6 bg-[#0a0f18]">
      {/* GitHub Auth + Repo Sync */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        <div className="p-4 rounded-xl border border-slate-800 bg-[#111927] space-y-3">
          <div className="flex items-center justify-between">
            <h3 className="text-sm font-semibold text-slate-100 flex items-center gap-2">
              <KeyRound className="w-4 h-4 text-cyan-400" />
              GitHub Authentication (Local-First)
            </h3>
            <button
              onClick={refreshSystem}
              className="text-xs text-slate-400 hover:text-slate-200 inline-flex items-center gap-1 cursor-pointer"
            >
              <RefreshCw className="w-3 h-3" /> Recheck
            </button>
          </div>
          {ghAuth && (
            <div
              className={`p-3 rounded-lg border text-xs flex items-start gap-2 ${
                ghAuth.authenticated
                  ? 'bg-emerald-950/25 border-emerald-500/35 text-emerald-200'
                  : 'bg-amber-950/25 border-amber-500/35 text-amber-200'
              }`}
            >
              {ghAuth.authenticated ? (
                <CheckCircle2 className="w-4 h-4 shrink-0 mt-0.5 text-emerald-400" />
              ) : (
                <XCircle className="w-4 h-4 shrink-0 mt-0.5 text-amber-400" />
              )}
              <div>
                <div className="font-semibold">
                  {ghAuth.authenticated
                    ? `Connected as @${ghAuth.login || 'user'} (${ghAuth.source})`
                    : 'Not Authenticated'}
                </div>
                <div className="text-slate-300 mt-0.5">{ghAuth.note}</div>
              </div>
            </div>
          )}
          <div className="flex gap-2">
            <input
              type="password"
              value={pat}
              onChange={(e) => setPat(e.target.value)}
              placeholder="Optional GitHub PAT (stored locally in SQLite; auto-uses `gh auth token` if omitted)"
              className="flex-1 px-3 py-1.5 text-xs rounded-md bg-[#0b101b] border border-slate-700 text-slate-200"
            />
            <button
              disabled={!pat.trim()}
              onClick={handleSavePat}
              className="px-3 py-1.5 rounded-md text-xs font-semibold bg-slate-800 hover:bg-slate-700 text-slate-100 border border-slate-700 disabled:opacity-40 cursor-pointer"
            >
              Save PAT
            </button>
          </div>
        </div>

        <div className="p-4 rounded-xl border border-slate-800 bg-[#111927] space-y-3">
          <div className="flex items-center justify-between">
            <h3 className="text-sm font-semibold text-slate-100 flex items-center gap-2">
              <GitBranch className="w-4 h-4 text-emerald-400" />
              Connect & Sync a Live GitHub Repo
            </h3>
            <div className="flex items-center gap-3">
              {activeRepo?.source === 'github' && (
                <button
                  disabled={syncing}
                  onClick={() =>
                    onSyncRepo(
                      activeRepo.owner,
                      activeRepo.name,
                      maxPrs,
                      activeRepo.local_path || undefined
                    )
                  }
                  className="inline-flex items-center gap-1 text-xs text-emerald-300 hover:text-emerald-200 disabled:opacity-40 cursor-pointer"
                >
                  <RefreshCw className={`w-3 h-3 ${syncing ? 'animate-spin' : ''}`} /> Re-sync{' '}
                  {activeRepo.full_name}
                </button>
              )}
              <button
                onClick={handleResetDemo}
                className="inline-flex items-center gap-1 text-xs text-slate-400 hover:text-cyan-300 cursor-pointer"
              >
                <RotateCcw className="w-3 h-3" /> Reset Demo Sandbox
              </button>
            </div>
          </div>
          <p className="text-xs text-slate-400">
            Pulls open PRs, diffs, CI statuses, `CONTRIBUTING.md`, and `.aprocalypse/rules.yaml`
            privately into your local SQLite database. Nothing is posted to GitHub automatically.
          </p>
          <div className="flex gap-2">
            <input
              value={repoInput}
              onChange={(e) => setRepoInput(e.target.value)}
              placeholder="owner/repo (e.g. scipy/scipy or COMBINE-lab/salmon)"
              className="flex-1 px-3 py-1.5 text-xs rounded-md bg-[#0b101b] border border-slate-700 text-slate-200 font-mono"
            />
            <input
              type="number"
              min={5}
              max={50}
              value={maxPrs}
              onChange={(e) => setMaxPrs(Number(e.target.value))}
              className="w-16 px-2 py-1.5 text-xs rounded-md bg-[#0b101b] border border-slate-700 text-slate-200 font-mono"
              title="Max open PRs to fetch"
            />
            <button
              disabled={syncing || !repoInput.trim()}
              onClick={handleSyncRepo}
              className="px-3.5 py-1.5 rounded-md text-xs font-semibold bg-emerald-600 hover:bg-emerald-500 text-white disabled:opacity-40 cursor-pointer"
            >
              {syncing ? 'Syncing...' : 'Sync PRs'}
            </button>
          </div>
          <input
            value={syncLocalPath}
            onChange={(e) => setSyncLocalPath(e.target.value)}
            placeholder="Optional local git clone path (e.g. /Users/you/src/salmon) for read-only worktree triage"
            className="w-full px-3 py-1.5 text-xs rounded-md bg-[#0b101b] border border-slate-800 text-slate-300 font-mono"
          />
        </div>
      </div>

      {/* Active Repo Local Worktree Clone Path */}
      {activeRepo && (
        <div className="p-4 rounded-xl border border-slate-800 bg-[#111927] space-y-2.5">
          <div className="flex items-center justify-between flex-wrap gap-2">
            <h3 className="text-sm font-semibold text-slate-100 flex items-center gap-2">
              <FolderGit2 className="w-4 h-4 text-cyan-400" />
              Local Git Clone for Read-Only PR Worktrees ({activeRepo.full_name})
            </h3>
            <span className="text-[11px] font-mono text-slate-400">
              CLI agents & local validation hooks run in isolated detached worktrees
            </span>
          </div>
          <div className="flex gap-2">
            <input
              value={repoLocalPath}
              onChange={(e) => setRepoLocalPath(e.target.value)}
              placeholder="/path/to/local/git/clone (optional)"
              className="flex-1 px-3 py-1.5 text-xs rounded-md bg-[#0b101b] border border-slate-700 text-slate-200 font-mono"
            />
            <button
              onClick={handleSaveLocalPath}
              className="px-3.5 py-1.5 rounded-md text-xs font-semibold bg-cyan-500/20 hover:bg-cyan-500/30 text-cyan-200 border border-cyan-500/40 cursor-pointer"
            >
              Save Clone Path
            </button>
          </div>
        </div>
      )}

      {/* Auto-Detected Local CLI Coding Agents */}
      <div className="p-4 rounded-xl border border-slate-800 bg-[#111927] space-y-3">
        <div>
          <h3 className="text-sm font-semibold text-slate-100 flex items-center gap-2">
            <Terminal className="w-4 h-4 text-cyan-400" />
            Detected Local CLI Coding Agents (No API Credits Required)
          </h3>
          <p className="text-xs text-slate-400">
            Use your existing personal Codex, Claude Code, or Gemini CLI subscriptions in read-only
            triage mode.
          </p>
        </div>
        <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
          {clis.map((cli) => (
            <div
              key={cli.tool}
              className={`p-3 rounded-lg border text-xs space-y-1 ${
                cli.installed
                  ? 'bg-emerald-950/20 border-emerald-500/30'
                  : 'bg-[#0b101b] border-slate-800 opacity-70'
              }`}
            >
              <div className="flex items-center justify-between">
                <span className="font-mono font-bold text-slate-100 uppercase">{cli.tool}</span>
                <span
                  className={`px-1.5 py-0.5 rounded font-mono text-[10px] ${
                    cli.installed
                      ? 'bg-emerald-500/20 text-emerald-300'
                      : 'bg-slate-800 text-slate-400'
                  }`}
                >
                  {cli.installed ? 'INSTALLED' : 'NOT FOUND'}
                </span>
              </div>
              <div className="font-mono text-[11px] text-slate-400 truncate">
                {cli.path || 'Not on PATH'}
              </div>
              {cli.version && (
                <div className="font-mono text-[10px] text-slate-500 truncate">{cli.version}</div>
              )}
            </div>
          ))}
        </div>
      </div>

      {/* Configured AI Providers */}
      <div className="space-y-3">
        <h3 className="text-sm font-semibold text-slate-100 flex items-center gap-2">
          <Bot className="w-4 h-4 text-violet-400" />
          Configured AI Providers (CLI Agents + BYO APIs + Local Ollama)
        </h3>
        <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
          {providers.map((p) => {
            const tr = testResults[p.id];
            return (
              <div
                key={p.id}
                className={`p-4 rounded-xl border space-y-3 ${
                  p.is_default
                    ? 'bg-[#121e31] border-cyan-500/45'
                    : 'bg-[#111927] border-slate-800'
                }`}
              >
                <div className="flex items-start justify-between gap-2">
                  <div>
                    <div className="flex items-center gap-2">
                      <Cpu className="w-3.5 h-3.5 text-cyan-400" />
                      <span className="text-sm font-semibold text-slate-100">{p.name}</span>
                    </div>
                    <div className="text-[11px] font-mono text-slate-400 mt-0.5">
                      kind: {p.kind} · role: {p.role}
                      {p.api_key_env ? ` · env: $${p.api_key_env}` : ''}
                    </div>
                  </div>
                  {p.is_default && (
                    <span className="px-2 py-0.5 rounded-full text-[10px] font-semibold bg-cyan-500/20 text-cyan-200 border border-cyan-500/40">
                      DEFAULT
                    </span>
                  )}
                </div>

                <div className="grid grid-cols-2 gap-2 text-xs">
                  <input
                    defaultValue={p.model}
                    onBlur={(e) => {
                      if (e.target.value !== p.model) {
                        handleUpdateProvider(p, { model: e.target.value });
                      }
                    }}
                    placeholder="Model (optional for CLI)"
                    className="px-2.5 py-1.5 rounded bg-[#0b101b] border border-slate-800 text-slate-200 font-mono"
                  />
                  <select
                    value={p.role}
                    onChange={(e) =>
                      handleUpdateProvider(p, {
                        role: e.target.value as ProviderConfig['role'],
                      })
                    }
                    className="px-2.5 py-1.5 rounded bg-[#0b101b] border border-slate-800 text-slate-200"
                  >
                    <option value="fast_triage">Role: Fast Triage</option>
                    <option value="deep_review">Role: Deep Review</option>
                    <option value="both">Role: Both</option>
                  </select>
                </div>

                {tr && (
                  <div
                    className={`p-2 rounded text-[11px] font-mono ${
                      tr.ok
                        ? 'bg-emerald-950/40 text-emerald-300 border border-emerald-500/30'
                        : 'bg-rose-950/40 text-rose-300 border border-rose-500/30'
                    }`}
                  >
                    {tr.message}
                  </div>
                )}

                <div className="flex items-center justify-between pt-1">
                  <label className="flex items-center gap-1.5 text-xs text-slate-300 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={p.enabled}
                      onChange={(e) => handleUpdateProvider(p, { enabled: e.target.checked })}
                      className="accent-cyan-500"
                    />
                    Enabled
                  </label>
                  <div className="flex items-center gap-2">
                    <button
                      disabled={testingId === p.id}
                      onClick={() => handleTestProvider(p.id)}
                      className="inline-flex items-center gap-1 px-2.5 py-1 rounded text-xs bg-slate-800 hover:bg-slate-700 text-slate-200 border border-slate-700 cursor-pointer"
                    >
                      <Zap className="w-3 h-3 text-amber-400" />
                      {testingId === p.id ? 'Testing...' : 'Test'}
                    </button>
                    {!p.is_default && (
                      <button
                        onClick={() =>
                          handleUpdateProvider(p, { is_default: true, enabled: true })
                        }
                        className="px-2.5 py-1 rounded text-xs bg-cyan-500/15 hover:bg-cyan-500/25 text-cyan-200 border border-cyan-500/35 cursor-pointer"
                      >
                        Set Default
                      </button>
                    )}
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
