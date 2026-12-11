import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Activity,
  Bot,
  FlaskConical,
  GitCompare,
  Inbox,
  Keyboard,
  Layers,
  RefreshCw,
  Settings,
  ShieldAlert,
  Sparkles,
  X,
} from 'lucide-react';
import { api } from './api';
import { CollisionMap } from './components/CollisionMap';
import { PrInspector, type InspectorCommandSignal } from './components/PrInspector';
import { ProvidersSettings } from './components/ProvidersSettings';
import { RulesStudio } from './components/RulesStudio';
import { TriageQueue } from './components/TriageQueue';
import { ValidationProfilesView } from './components/ValidationProfilesView';
import type {
  PrDashboardItem,
  ProviderConfig,
  Repository,
  TriageProgressEvent,
  ValidationProfile,
} from './types';

type ViewId = 'queue' | 'collisions' | 'rules' | 'profiles' | 'settings';
const ALL_REPOS_ID = '__all__';

export default function App() {
  const initialParams = new URLSearchParams(window.location.search);
  const initialView = (initialParams.get('view') as ViewId) || 'queue';
  const initialPr = initialParams.get('pr');

  const [view, setView] = useState<ViewId>(
    ['queue', 'collisions', 'rules', 'profiles', 'settings'].includes(initialView)
      ? initialView
      : 'queue'
  );
  const [repos, setRepos] = useState<Repository[]>([]);
  const [activeRepoId, setActiveRepoId] = useState<string>('');
  const [prs, setPrs] = useState<PrDashboardItem[]>([]);
  const [visiblePrIds, setVisiblePrIds] = useState<string[]>([]);
  const [selectedPrId, setSelectedPrId] = useState<string | null>(initialPr);
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());
  const [includeClosed, setIncludeClosed] = useState(false);
  const [providers, setProviders] = useState<ProviderConfig[]>([]);
  const [activeProviderId, setActiveProviderId] = useState<string>('');
  const [profiles, setProfiles] = useState<ValidationProfile[]>([]);
  const [conflictCount, setConflictCount] = useState(0);
  const [isBatchRunning, setIsBatchRunning] = useState(false);
  const [syncingRepo, setSyncingRepo] = useState<string | null>(null);
  const [refreshingRepos, setRefreshingRepos] = useState(false);
  const [refreshNonce, setRefreshNonce] = useState(0);
  const [sseStatus, setSseStatus] = useState<TriageProgressEvent | null>(null);
  const [toast, setToast] = useState<{ msg: string; isError?: boolean } | null>(null);
  const [showShortcuts, setShowShortcuts] = useState(false);
  const [inspectorCmd, setInspectorCmd] = useState<InspectorCommandSignal | null>(null);
  const searchInputRef = useRef<HTMLInputElement | null>(null);

  const notify = useCallback((msg: string, isError = false) => {
    setToast({ msg, isError });
    window.setTimeout(() => {
      setToast((prev) => (prev?.msg === msg ? null : prev));
    }, 4500);
  }, []);

  const refreshReposOnly = useCallback(async () => {
    try {
      const repoRes = await api.listRepos();
      setRepos(repoRes.repositories);
      return repoRes.repositories;
    } catch {
      return null;
    }
  }, []);

  async function bootstrap(preferRepoId?: string, preferProviderId?: string) {
    try {
      const [repoRes, provRes, profRes] = await Promise.all([
        api.listRepos(),
        api.listProviders(),
        api.listValidationProfiles(),
      ]);
      setRepos(repoRes.repositories);
      setProviders(provRes.providers);
      setProfiles(profRes.profiles);

      const enabledProvs = provRes.providers.filter((p) => p.enabled);
      const defaultProv =
        enabledProvs.find((p) => p.is_default) || enabledProvs[0] || provRes.providers[0];
      setActiveProviderId((prev) => {
        if (preferProviderId && enabledProvs.some((p) => p.id === preferProviderId)) {
          return preferProviderId;
        }
        if (prev && enabledProvs.some((p) => p.id === prev)) {
          return prev;
        }
        return defaultProv?.id || '';
      });

      const nextRepo =
        preferRepoId ||
        activeRepoId ||
        repoRes.repositories[0]?.id ||
        '';
      if (nextRepo) {
        setActiveRepoId(nextRepo);
      }
      return repoRes.repositories;
    } catch (e: unknown) {
      notify(e instanceof Error ? e.message : 'Failed to connect to aPRocalypse backend', true);
      return null;
    }
  }

  async function loadPrsAndRules(repoId: string, closed = includeClosed) {
    if (!repoId) return;
    try {
      if (repoId === ALL_REPOS_ID) {
        const prRes = await api.listAllPrs(closed);
        setPrs(prRes.items);
        setSelectedPrId((prev) => {
          if (prRes.items.length === 0) return null;
          if (prev && prRes.items.some((i) => i.pr.id === prev)) return prev;
          return prRes.items[0].pr.id;
        });
        return;
      }
      const [prRes, rulesRes] = await Promise.all([
        api.listPrs(repoId, closed),
        api.getRepoRules(repoId),
      ]);
      setPrs(prRes.items);
      setConflictCount(rulesRes.resolved.conflicts.length);
      setSelectedPrId((prev) => {
        if (prRes.items.length === 0) return null;
        if (prev && prRes.items.some((i) => i.pr.id === prev)) return prev;
        return prRes.items[0].pr.id;
      });
    } catch (e: unknown) {
      notify(e instanceof Error ? e.message : 'Failed to load repository PRs', true);
    }
  }

  async function handleSyncRepo(
    owner: string,
    name: string,
    maxPrs: number,
    localPath?: string
  ): Promise<boolean> {
    setSyncingRepo(`${owner}/${name}`);
    try {
      const res = await api.syncRepo(owner, name, maxPrs, localPath);
      // Upsert into `repos` synchronously in the same render batch as `setActiveRepoId`
      // so the repo <select> immediately contains and displays the newly synced repository.
      setRepos((prev) => {
        const idx = prev.findIndex((r) => r.id === res.repository.id);
        if (idx >= 0) {
          const copy = [...prev];
          copy[idx] = res.repository;
          return copy;
        }
        return [...prev, res.repository];
      });
      setSelectedPrId(null);
      setSelectedIds(new Set());
      setActiveRepoId(res.repository.id);
      setView('queue');
      notify(`Synced ${res.synced_prs} open PR(s) from ${res.repository.full_name}.`);
      await Promise.all([
        bootstrap(res.repository.id),
        loadPrsAndRules(res.repository.id, includeClosed),
      ]);
      setRefreshNonce((n) => n + 1);
      return true;
    } catch (e: unknown) {
      notify(e instanceof Error ? e.message : 'GitHub sync failed', true);
      // If the repo row was saved before a mid-sync failure, ensure the selector still shows it.
      await refreshReposOnly();
      return false;
    } finally {
      setSyncingRepo(null);
    }
  }

  async function handleManualRefresh() {
    setRefreshingRepos(true);
    try {
      await bootstrap(activeRepoId || undefined);
      if (activeRepoId) {
        await loadPrsAndRules(activeRepoId, includeClosed);
      }
      setRefreshNonce((n) => n + 1);
    } finally {
      setRefreshingRepos(false);
    }
  }

  useEffect(() => {
    bootstrap();
  }, []);

  // Re-sync repo list on window focus so repos synced via CLI or another tab appear immediately
  useEffect(() => {
    const onFocus = () => {
      void refreshReposOnly();
    };
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  }, [refreshReposOnly]);

  useEffect(() => {
    if (activeRepoId) {
      loadPrsAndRules(activeRepoId, includeClosed);
    }
  }, [activeRepoId, includeClosed]);

  // Subscribe to live SSE triage progress stream
  useEffect(() => {
    if (new URLSearchParams(window.location.search).get('nosse') === '1') return;
    const es = new EventSource('/api/events/triage');
    es.addEventListener('triage_progress', (ev) => {
      try {
        const parsed: TriageProgressEvent = JSON.parse((ev as MessageEvent).data);
        setSseStatus(parsed);
        if (parsed.stage === 'completed' || parsed.stage === 'failed') {
          window.setTimeout(() => {
            setSseStatus((curr) => (curr?.pr_id === parsed.pr_id ? null : curr));
          }, 3000);
        }
      } catch {
        // ignore parse noise
      }
    });
    return () => es.close();
  }, []);

  const isAllReposMode = activeRepoId === ALL_REPOS_ID;

  const selectedPrItem = useMemo(
    () => prs.find((i) => i.pr.id === selectedPrId) || null,
    [prs, selectedPrId]
  );

  // Concrete repo ID for repo-scoped views (Collisions / Rules / Settings)
  const effectiveSingleRepoId = useMemo(() => {
    if (!isAllReposMode && activeRepoId) return activeRepoId;
    if (selectedPrItem) return selectedPrItem.pr.repo_id;
    return repos[0]?.id || '';
  }, [isAllReposMode, activeRepoId, selectedPrItem, repos]);

  const activeRepo = useMemo(
    () => repos.find((r) => r.id === effectiveSingleRepoId) || null,
    [repos, effectiveSingleRepoId]
  );

  const activeProvider = useMemo(
    () => providers.find((p) => p.id === activeProviderId) || providers[0] || null,
    [providers, activeProviderId]
  );

  const stats = useMemo(() => {
    const open = prs.filter((i) => i.pr.state === 'open');
    const fastTrack = open.filter((i) => i.merge_preflight.safe_to_merge).length;
    const colliding = open.filter((i) => i.collision_count > 0).length;
    const blockers = open.filter((i) =>
      i.pr.static_flags.some((f) => f.severity === 'blocker')
    ).length;
    return { open: open.length, fastTrack, colliding, blockers };
  }, [prs]);

  // Keyboard-first triage shortcuts (disabled when typing in inputs/textareas/selects)
  useEffect(() => {
    function sendInspector(action: InspectorCommandSignal['action']) {
      setInspectorCmd((prev) => ({ seq: (prev?.seq || 0) + 1, action }));
    }

    function onKeyDown(e: KeyboardEvent) {
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      const target = e.target as HTMLElement | null;
      const tag = target?.tagName?.toLowerCase() || '';
      if (tag === 'input' || tag === 'textarea' || tag === 'select' || target?.isContentEditable) {
        if (e.key === 'Escape') {
          target?.blur();
        }
        return;
      }

      if (e.key === 'Escape') {
        setShowShortcuts(false);
        return;
      }
      if (e.key === '?') {
        e.preventDefault();
        setShowShortcuts((v) => !v);
        return;
      }
      if (view !== 'queue') return;

      if (e.key === '/') {
        e.preventDefault();
        searchInputRef.current?.focus();
        return;
      }

      if (e.key === 'j' || e.key === 'ArrowDown') {
        e.preventDefault();
        const list = visiblePrIds.length > 0 ? visiblePrIds : prs.map((p) => p.pr.id);
        if (list.length === 0) return;
        const idx = selectedPrId ? list.indexOf(selectedPrId) : -1;
        setSelectedPrId(list[(idx + 1) % list.length]);
        return;
      }

      if (e.key === 'k' || e.key === 'ArrowUp') {
        e.preventDefault();
        const list = visiblePrIds.length > 0 ? visiblePrIds : prs.map((p) => p.pr.id);
        if (list.length === 0) return;
        const idx = selectedPrId ? list.indexOf(selectedPrId) : 0;
        setSelectedPrId(list[(idx - 1 + list.length) % list.length]);
        return;
      }

      switch (e.key) {
        case '1':
          sendInspector('tab:triage');
          break;
        case '2':
        case 'd':
          sendInspector('tab:diff');
          break;
        case '3':
        case 'c':
          sendInspector('tab:discussion');
          break;
        case '4':
        case 'g':
          sendInspector('tab:gates');
          break;
        case '5':
        case 'r':
          sendInspector('tab:reply');
          break;
        case 't':
          sendInspector('triage');
          break;
        case 'm':
          sendInspector('merge');
          break;
      }
    }

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [view, visiblePrIds, prs, selectedPrId]);

  function handleToggleSelect(id: string) {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  async function handleBatchTriage(ids: string[]) {
    if (ids.length === 0) return;
    setIsBatchRunning(true);
    try {
      // Group by repo_id so batch triage works cleanly in All Repositories mode too
      const byRepo = new Map<string, string[]>();
      for (const id of ids) {
        const item = prs.find((p) => p.pr.id === id);
        const rid = item?.pr.repo_id || effectiveSingleRepoId;
        if (!rid) continue;
        const list = byRepo.get(rid) || [];
        list.push(id);
        byRepo.set(rid, list);
      }

      let completed = 0;
      let requested = 0;
      const errors: string[] = [];
      for (const [rid, rIds] of byRepo.entries()) {
        const res = await api.triageBatch(rid, rIds, activeProvider?.id);
        completed += res.completed;
        requested += res.requested;
        errors.push(...res.errors);
      }

      await loadPrsAndRules(activeRepoId);
      setRefreshNonce((n) => n + 1);
      setSelectedIds(new Set());
      notify(
        `Batch triage complete: ${completed}/${requested} PRs triaged${
          errors.length > 0 ? ` (${errors.length} errors)` : ''
        }.`,
        errors.length > 0
      );
    } catch (e: unknown) {
      notify(e instanceof Error ? e.message : 'Batch triage failed', true);
    } finally {
      setIsBatchRunning(false);
    }
  }

  return (
    <div className="h-screen w-screen flex flex-col overflow-hidden bg-[#0a0f18] text-slate-100">
      {/* Top Command Bar */}
      <header className="h-14 shrink-0 border-b border-slate-800/90 bg-[#0d1421] px-4 flex items-center justify-between gap-3">
        <div className="flex items-center gap-3 min-w-0">
          {/* Brand */}
          <div className="flex items-center gap-2.5 shrink-0">
            <img
              src="/logo-icon.png"
              alt="aPRocalypse logo"
              className="w-8 h-8 rounded-lg border border-slate-700/70 shadow-sm shadow-cyan-500/20 object-cover"
            />
            <div className="leading-tight">
              <div className="text-sm font-bold tracking-tight text-slate-100">aPRocalypse</div>
              <div className="text-[10px] font-mono text-cyan-400/90 whitespace-nowrap">
                scientific PR triage
              </div>
            </div>
          </div>

          {/* Repo Switcher (includes All Repositories unified inbox) */}
          <div className="flex items-center gap-1 shrink-0">
            <select
              value={activeRepoId}
              onChange={(e) => {
                setActiveRepoId(e.target.value);
                setSelectedPrId(null);
              }}
              className="text-xs font-mono px-2.5 py-1.5 rounded-md bg-[#111927] border border-slate-700/80 text-slate-100 max-w-[225px] shrink-0"
            >
              <option value={ALL_REPOS_ID}>
                All Repositories ({repos.length}) [Inbox]
              </option>
              {repos.map((r) => (
                <option key={r.id} value={r.id}>
                  {r.full_name} {r.source === 'demo' ? '[Demo Bio]' : '[GitHub]'}
                </option>
              ))}
            </select>
            <button
              onClick={handleManualRefresh}
              disabled={refreshingRepos}
              title="Refresh repositories & PR queue"
              className="p-1.5 rounded-md bg-[#111927] border border-slate-700/80 text-slate-400 hover:text-cyan-300 hover:border-cyan-500/40 disabled:opacity-50 transition cursor-pointer"
            >
              <RefreshCw className={`w-3.5 h-3.5 ${refreshingRepos ? 'animate-spin' : ''}`} />
            </button>
          </div>

          {/* Navigation Tabs */}
          <nav className="flex items-center gap-1 shrink-0">
            {(
              [
                {
                  id: 'queue',
                  label: 'Triage Queue',
                  icon: <Inbox className="w-3.5 h-3.5 shrink-0" />,
                  badge: stats.open,
                },
                {
                  id: 'collisions',
                  label: 'Collisions',
                  icon: <GitCompare className="w-3.5 h-3.5 shrink-0" />,
                  badge: stats.colliding || undefined,
                },
                {
                  id: 'rules',
                  label: 'Rules & Packs',
                  icon: <Layers className="w-3.5 h-3.5 shrink-0" />,
                  badge: conflictCount || undefined,
                  danger: conflictCount > 0,
                },
                {
                  id: 'profiles',
                  label: 'Validation',
                  icon: <FlaskConical className="w-3.5 h-3.5 shrink-0" />,
                },
                {
                  id: 'settings',
                  label: 'Providers',
                  icon: <Settings className="w-3.5 h-3.5 shrink-0" />,
                },
              ] as {
                id: ViewId;
                label: string;
                icon: React.ReactNode;
                badge?: number;
                danger?: boolean;
              }[]
            ).map((nav) => {
              const active = view === nav.id;
              return (
                <button
                  key={nav.id}
                  onClick={() => setView(nav.id)}
                  className={`inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-md text-xs font-medium whitespace-nowrap transition cursor-pointer ${
                    active
                      ? 'bg-cyan-500/15 text-cyan-200 border border-cyan-500/35'
                      : 'text-slate-400 hover:text-slate-200 hover:bg-slate-800/60 border border-transparent'
                  }`}
                >
                  {nav.icon}
                  <span className="hidden lg:inline">{nav.label}</span>
                  {nav.badge !== undefined && (
                    <span
                      className={`font-mono text-[10px] px-1.5 py-0.2 rounded-full ${
                        nav.danger
                          ? 'bg-rose-500/25 text-rose-200'
                          : active
                            ? 'bg-cyan-500/25 text-cyan-100'
                            : 'bg-slate-800 text-slate-400'
                      }`}
                    >
                      {nav.badge}
                    </span>
                  )}
                </button>
              );
            })}
          </nav>
        </div>

        {/* Right: Quick Stats + Active AI Provider Switcher */}
        <div className="flex items-center gap-3 shrink-0">
          <div className="hidden 2xl:flex items-center gap-3 text-[11px] font-mono text-slate-400 border-r border-slate-800 pr-3">
            <span className="flex items-center gap-1 text-emerald-300">
              <Sparkles className="w-3 h-3" /> {stats.fastTrack} merge-ready
            </span>
            <span className="flex items-center gap-1 text-rose-300">
              <ShieldAlert className="w-3 h-3" /> {stats.blockers} blockers
            </span>
          </div>

          <div className="flex items-center gap-1.5">
            <Bot className="w-3.5 h-3.5 text-cyan-400" />
            <select
              value={activeProviderId}
              onChange={(e) => setActiveProviderId(e.target.value)}
              className="text-xs font-mono px-2 py-1.5 rounded-md bg-[#111927] border border-slate-700/80 text-slate-200 max-w-[220px]"
              title="Active AI Agent / Provider for triage and reply drafting"
            >
              {providers
                .filter((p) => p.enabled)
                .map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name}
                  </option>
                ))}
            </select>
          </div>
        </div>
      </header>

      {/* Main Content Area */}
      <main className="flex-1 min-h-0 flex overflow-hidden">
        {view === 'queue' && (
          <div className="flex-1 min-h-0 flex">
            <div className="w-[46%] min-w-[540px] max-w-[680px] h-full min-h-0">
              <TriageQueue
                items={prs}
                selectedPrId={selectedPrId}
                onSelectPr={setSelectedPrId}
                selectedIds={selectedIds}
                onToggleSelect={handleToggleSelect}
                onBatchTriage={handleBatchTriage}
                includeClosed={includeClosed}
                onToggleIncludeClosed={setIncludeClosed}
                isBatchRunning={isBatchRunning}
                showRepoBadge={isAllReposMode}
                searchInputRef={searchInputRef}
                onVisiblePrIdsChange={setVisiblePrIds}
                onOpenShortcuts={() => setShowShortcuts(true)}
              />
            </div>
            <div className="flex-1 min-w-0 h-full min-h-0 flex">
              {selectedPrId ? (
                <PrInspector
                  prId={selectedPrId}
                  refreshNonce={refreshNonce}
                  activeProvider={activeProvider}
                  profiles={profiles}
                  repoSource={
                    (selectedPrItem?.repo_source as 'github' | 'demo') ||
                    activeRepo?.source ||
                    'demo'
                  }
                  commandSignal={inspectorCmd}
                  onMutated={() => loadPrsAndRules(activeRepoId)}
                  onOpenCollisions={() => setView('collisions')}
                  onSelectPr={(id) => setSelectedPrId(id)}
                  onNotify={notify}
                />
              ) : (
                <div className="flex-1 flex items-center justify-center text-sm text-slate-500">
                  Select a pull request from the queue to inspect triage analysis, diffs, and
                  validation gates.
                </div>
              )}
            </div>
          </div>
        )}

        {view === 'collisions' && effectiveSingleRepoId && (
          <div className="flex-1 min-h-0">
            <CollisionMap
              repoId={effectiveSingleRepoId}
              onInspectPr={(prId) => {
                setSelectedPrId(prId);
                setView('queue');
              }}
              onRecomputed={() => {
                void loadPrsAndRules(activeRepoId);
                setRefreshNonce((n) => n + 1);
              }}
              onNotify={notify}
            />
          </div>
        )}

        {view === 'rules' && effectiveSingleRepoId && (
          <div className="flex-1 min-h-0">
            <RulesStudio
              repoId={effectiveSingleRepoId}
              activeProvider={activeProvider}
              onRulesChanged={setConflictCount}
              onNotify={notify}
            />
          </div>
        )}

        {view === 'profiles' && (
          <div className="flex-1 min-h-0">
            <ValidationProfilesView
              profiles={profiles}
              onChanged={() => bootstrap(activeRepoId)}
              onNotify={notify}
            />
          </div>
        )}

        {view === 'settings' && (
          <div className="flex-1 min-h-0">
            <ProvidersSettings
              activeRepo={activeRepo}
              providers={providers}
              syncingRepo={syncingRepo}
              onSyncRepo={handleSyncRepo}
              onProvidersChanged={(preferProviderId) => bootstrap(activeRepoId, preferProviderId)}
              onRepoSynced={async (repoId) => {
                setSelectedPrId(null);
                setSelectedIds(new Set());
                await bootstrap(repoId);
                setActiveRepoId(repoId);
                setView('queue');
                await loadPrsAndRules(repoId, includeClosed);
                setRefreshNonce((n) => n + 1);
              }}
              onNotify={notify}
            />
          </div>
        )}
      </main>

      {/* Keyboard Shortcuts Help Overlay */}
      {showShortcuts && (
        <div
          className="fixed inset-0 z-50 bg-black/65 backdrop-blur-xs flex items-center justify-center p-4"
          onClick={() => setShowShortcuts(false)}
        >
          <div
            className="w-full max-w-md rounded-xl border border-slate-700 bg-[#0e1523] p-5 shadow-2xl space-y-4"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-semibold text-slate-100 flex items-center gap-2">
                <Keyboard className="w-4 h-4 text-cyan-400" />
                Keyboard Triage Shortcuts
              </h3>
              <button
                onClick={() => setShowShortcuts(false)}
                className="text-slate-400 hover:text-slate-200 cursor-pointer"
              >
                <X className="w-4 h-4" />
              </button>
            </div>
            <div className="grid grid-cols-1 gap-2 text-xs">
              {[
                ['j / k or ↓ / ↑', 'Select next / previous PR in queue'],
                ['/', 'Focus PR search filter'],
                ['1', 'Triage & Rules tab'],
                ['2 or d', 'Diff & AST Flags tab'],
                ['3 or c', 'Discussion timeline tab'],
                ['4 or g', 'Validation Gates tab'],
                ['5 or r', 'Reply Drafter tab'],
                ['t', 'Run Re-Triage / Delta Re-Triage on selected PR'],
                ['m', 'Guardrailed Safe Merge (if all 5 checks pass)'],
                ['? / Esc', 'Toggle or close this shortcut sheet'],
              ].map(([keys, desc]) => (
                <div
                  key={keys}
                  className="flex items-center justify-between py-1.5 border-b border-slate-800/80 last:border-0"
                >
                  <span className="text-slate-300">{desc}</span>
                  <kbd className="px-2 py-0.5 rounded bg-[#152033] border border-slate-700 font-mono text-[11px] text-cyan-200">
                    {keys}
                  </kbd>
                </div>
              ))}
            </div>
          </div>
        </div>
      )}

      {/* Live Syncing Progress Toast */}
      {syncingRepo && !sseStatus && (
        <div className="fixed bottom-4 left-4 z-50 px-3.5 py-2.5 rounded-lg bg-[#111927] border border-emerald-500/40 shadow-xl text-xs flex items-center gap-2.5 max-w-md">
          <RefreshCw className="w-4 h-4 text-emerald-400 animate-spin shrink-0" />
          <div className="min-w-0">
            <div className="font-mono text-emerald-200 font-semibold">
              Syncing {syncingRepo}...
            </div>
            <div className="text-slate-300 truncate">
              Fetching open PRs, diffs, CI checks, and comments from GitHub
            </div>
          </div>
        </div>
      )}

      {/* Live SSE Progress Toast */}
      {sseStatus && (
        <div className="fixed bottom-4 left-4 z-50 px-3.5 py-2.5 rounded-lg bg-[#111927] border border-cyan-500/40 shadow-xl text-xs flex items-center gap-2.5 max-w-md">
          <Activity className="w-4 h-4 text-cyan-400 animate-pulse shrink-0" />
          <div className="min-w-0">
            <div className="font-mono text-cyan-200 font-semibold">
              PR #{sseStatus.pr_number} · {sseStatus.stage} ({sseStatus.progress_pct}%)
            </div>
            <div className="text-slate-300 truncate">{sseStatus.message}</div>
          </div>
        </div>
      )}

      {/* Action Toast */}
      {toast && (
        <div
          className={`fixed bottom-4 right-4 z-50 px-4 py-2.5 rounded-lg border shadow-xl text-xs font-medium max-w-md ${
            toast.isError
              ? 'bg-rose-950/95 border-rose-500/50 text-rose-100'
              : 'bg-[#111927]/95 border-emerald-500/45 text-emerald-100'
          }`}
        >
          {toast.msg}
        </div>
      )}
    </div>
  );
}
