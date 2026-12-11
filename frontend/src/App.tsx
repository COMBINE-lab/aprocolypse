import { useEffect, useMemo, useState } from 'react';
import {
  Activity,
  Bot,
  FlaskConical,
  GitCompare,
  Inbox,
  Layers,
  Settings,
  ShieldAlert,
  Sparkles,
} from 'lucide-react';
import { api } from './api';
import { CollisionMap } from './components/CollisionMap';
import { PrInspector } from './components/PrInspector';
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
  const [selectedPrId, setSelectedPrId] = useState<string | null>(initialPr);
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());
  const [includeClosed, setIncludeClosed] = useState(false);
  const [providers, setProviders] = useState<ProviderConfig[]>([]);
  const [activeProviderId, setActiveProviderId] = useState<string>('');
  const [profiles, setProfiles] = useState<ValidationProfile[]>([]);
  const [conflictCount, setConflictCount] = useState(0);
  const [isBatchRunning, setIsBatchRunning] = useState(false);
  const [sseStatus, setSseStatus] = useState<TriageProgressEvent | null>(null);
  const [toast, setToast] = useState<{ msg: string; isError?: boolean } | null>(null);

  function notify(msg: string, isError = false) {
    setToast({ msg, isError });
    window.setTimeout(() => {
      setToast((prev) => (prev?.msg === msg ? null : prev));
    }, 4500);
  }

  async function bootstrap(preferRepoId?: string) {
    try {
      const [repoRes, provRes, profRes] = await Promise.all([
        api.listRepos(),
        api.listProviders(),
        api.listValidationProfiles(),
      ]);
      setRepos(repoRes.repositories);
      setProviders(provRes.providers);
      setProfiles(profRes.profiles);

      const defaultProv =
        provRes.providers.find((p) => p.is_default && p.enabled) || provRes.providers[0];
      if (defaultProv && !activeProviderId) {
        setActiveProviderId(defaultProv.id);
      }

      const nextRepo =
        preferRepoId ||
        activeRepoId ||
        repoRes.repositories[0]?.id ||
        '';
      if (nextRepo) {
        setActiveRepoId(nextRepo);
      }
    } catch (e: unknown) {
      notify(e instanceof Error ? e.message : 'Failed to connect to aPRocolypse backend', true);
    }
  }

  async function loadPrsAndRules(repoId: string, closed = includeClosed) {
    if (!repoId) return;
    try {
      const [prRes, rulesRes] = await Promise.all([
        api.listPrs(repoId, closed),
        api.getRepoRules(repoId),
      ]);
      setPrs(prRes.items);
      setConflictCount(rulesRes.resolved.conflicts.length);
      if (
        prRes.items.length > 0 &&
        (!selectedPrId || !prRes.items.some((i) => i.pr.id === selectedPrId))
      ) {
        setSelectedPrId(prRes.items[0].pr.id);
      }
    } catch (e: unknown) {
      notify(e instanceof Error ? e.message : 'Failed to load repository PRs', true);
    }
  }

  useEffect(() => {
    bootstrap();
  }, []);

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

  const activeRepo = useMemo(
    () => repos.find((r) => r.id === activeRepoId) || null,
    [repos, activeRepoId]
  );

  const activeProvider = useMemo(
    () => providers.find((p) => p.id === activeProviderId) || providers[0] || null,
    [providers, activeProviderId]
  );

  const stats = useMemo(() => {
    const open = prs.filter((i) => i.pr.state === 'open');
    const fastTrack = open.filter((i) => i.merge_preflight.safe_to_merge).length;
    const colliding = open.filter((i) => i.collision_count > 0).length;
    const blockers = open.filter(
      (i) => i.pr.static_flags.some((f) => f.severity === 'blocker')
    ).length;
    return { open: open.length, fastTrack, colliding, blockers };
  }, [prs]);

  function handleToggleSelect(id: string) {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  async function handleBatchTriage(ids: string[]) {
    if (!activeRepoId || ids.length === 0) return;
    setIsBatchRunning(true);
    try {
      const res = await api.triageBatch(activeRepoId, ids, activeProvider?.id);
      await loadPrsAndRules(activeRepoId);
      setSelectedIds(new Set());
      notify(
        `Batch triage complete: ${res.completed}/${res.requested} PRs triaged${
          res.errors.length > 0 ? ` (${res.errors.length} errors)` : ''
        }.`,
        res.errors.length > 0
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
              alt="aPRocolypse logo"
              className="w-8 h-8 rounded-lg border border-slate-700/70 shadow-sm shadow-cyan-500/20 object-cover"
            />
            <div className="leading-tight">
              <div className="text-sm font-bold tracking-tight text-slate-100">aPRocolypse</div>
              <div className="text-[10px] font-mono text-cyan-400/90 whitespace-nowrap">
                scientific PR triage
              </div>
            </div>
          </div>

          {/* Repo Switcher */}
          <select
            value={activeRepoId}
            onChange={(e) => {
              setActiveRepoId(e.target.value);
              setSelectedPrId(null);
            }}
            className="text-xs font-mono px-2.5 py-1.5 rounded-md bg-[#111927] border border-slate-700/80 text-slate-100 max-w-[215px] shrink-0"
          >
            {repos.map((r) => (
              <option key={r.id} value={r.id}>
                {r.full_name} {r.source === 'demo' ? '[Demo Bio]' : '[GitHub]'}
              </option>
            ))}
          </select>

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
              />
            </div>
            <div className="flex-1 min-w-0 h-full min-h-0 flex">
              {selectedPrId ? (
                <PrInspector
                  prId={selectedPrId}
                  activeProvider={activeProvider}
                  profiles={profiles}
                  repoSource={activeRepo?.source || 'demo'}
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

        {view === 'collisions' && activeRepoId && (
          <div className="flex-1 min-h-0">
            <CollisionMap
              repoId={activeRepoId}
              onInspectPr={(prId) => {
                setSelectedPrId(prId);
                setView('queue');
              }}
              onNotify={notify}
            />
          </div>
        )}

        {view === 'rules' && activeRepoId && (
          <div className="flex-1 min-h-0">
            <RulesStudio
              repoId={activeRepoId}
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
              onProvidersChanged={() => bootstrap(activeRepoId)}
              onRepoSynced={(repoId) => {
                bootstrap(repoId);
                setActiveRepoId(repoId);
                setView('queue');
              }}
              onNotify={notify}
            />
          </div>
        )}
      </main>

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
