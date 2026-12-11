import { useEffect, useMemo, useState, type RefObject } from 'react';
import {
  AlertTriangle,
  Bot,
  CheckCircle2,
  FlaskConical,
  GitCompare,
  GitMerge,
  Keyboard,
  MessageSquare,
  RefreshCw,
  Search,
  Sparkles,
} from 'lucide-react';
import type { PrDashboardItem, TriageCategory } from '../types';
import { CATEGORY_META, CategoryBadge, CiBadge, RiskBar } from './Badges';

type FilterLane =
  | 'all'
  | TriageCategory
  | 'needs_retriage'
  | 'has_collisions'
  | 'fast_track_ready';

export function TriageQueue({
  items,
  selectedPrId,
  onSelectPr,
  selectedIds,
  onToggleSelect,
  onBatchTriage,
  includeClosed,
  onToggleIncludeClosed,
  isBatchRunning,
  showRepoBadge = false,
  searchInputRef,
  onVisiblePrIdsChange,
  onOpenShortcuts,
}: {
  items: PrDashboardItem[];
  selectedPrId: string | null;
  onSelectPr: (id: string) => void;
  selectedIds: Set<string>;
  onToggleSelect: (id: string) => void;
  onBatchTriage: (ids: string[]) => void;
  includeClosed: boolean;
  onToggleIncludeClosed: (v: boolean) => void;
  isBatchRunning: boolean;
  showRepoBadge?: boolean;
  searchInputRef?: RefObject<HTMLInputElement | null>;
  onVisiblePrIdsChange?: (ids: string[]) => void;
  onOpenShortcuts?: () => void;
}) {
  const [lane, setLane] = useState<FilterLane>('all');
  const [query, setQuery] = useState('');

  const counts = useMemo(() => {
    const map: Record<string, number> = {
      all: items.length,
      fast_track_safe: 0,
      likely_good_needs_validation: 0,
      behavioral_algorithmic_change: 0,
      large_feature: 0,
      duplicate_competing: 0,
      policy_violation: 0,
      needs_retriage: 0,
      has_collisions: 0,
      fast_track_ready: 0,
    };
    for (const it of items) {
      if (it.latest_triage) {
        map[it.latest_triage.category] = (map[it.latest_triage.category] || 0) + 1;
      }
      if (it.needs_retriage) map.needs_retriage++;
      if (it.collision_count > 0) map.has_collisions++;
      if (it.merge_preflight.safe_to_merge) map.fast_track_ready++;
    }
    return map;
  }, [items]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return items.filter((it) => {
      if (lane === 'needs_retriage' && !it.needs_retriage) return false;
      else if (lane === 'has_collisions' && it.collision_count === 0) return false;
      else if (lane === 'fast_track_ready' && !it.merge_preflight.safe_to_merge) return false;
      else if (
        lane !== 'all' &&
        lane !== 'needs_retriage' &&
        lane !== 'has_collisions' &&
        lane !== 'fast_track_ready'
      ) {
        if (it.latest_triage?.category !== lane) return false;
      }

      if (!q) return true;
      return (
        it.pr.title.toLowerCase().includes(q) ||
        it.pr.author.toLowerCase().includes(q) ||
        (it.repo_full_name || '').toLowerCase().includes(q) ||
        `#${it.pr.number}`.includes(q) ||
        it.pr.files.some((f) => f.path.toLowerCase().includes(q))
      );
    });
  }, [items, lane, query]);

  useEffect(() => {
    onVisiblePrIdsChange?.(filtered.map((i) => i.pr.id));
  }, [filtered, onVisiblePrIdsChange]);

  const laneEntries: { id: FilterLane; label: string; dot?: string }[] = [
    { id: 'all', label: 'All PRs' },
    { id: 'fast_track_ready', label: 'Merge-Ready Safe', dot: 'bg-emerald-400' },
    { id: 'fast_track_safe', label: CATEGORY_META.fast_track_safe.short, dot: 'bg-emerald-400' },
    {
      id: 'likely_good_needs_validation',
      label: CATEGORY_META.likely_good_needs_validation.short,
      dot: 'bg-cyan-400',
    },
    {
      id: 'behavioral_algorithmic_change',
      label: CATEGORY_META.behavioral_algorithmic_change.short,
      dot: 'bg-amber-400',
    },
    { id: 'large_feature', label: CATEGORY_META.large_feature.short, dot: 'bg-violet-400' },
    {
      id: 'duplicate_competing',
      label: CATEGORY_META.duplicate_competing.short,
      dot: 'bg-orange-400',
    },
    { id: 'policy_violation', label: CATEGORY_META.policy_violation.short, dot: 'bg-rose-400' },
    { id: 'needs_retriage', label: 'Needs Delta Re-Triage', dot: 'bg-sky-400' },
    { id: 'has_collisions', label: 'Has Collisions', dot: 'bg-fuchsia-400' },
  ];

  return (
    <div className="flex h-full min-h-0">
      {/* Left Lane Rail */}
      <aside className="w-56 shrink-0 border-r border-slate-800/90 bg-[#0d1421] p-3 flex flex-col gap-1 overflow-y-auto">
        <div className="text-[11px] font-semibold uppercase tracking-wider text-slate-400 px-2 pb-1.5">
          Triage Lanes
        </div>
        {laneEntries.map((entry) => {
          const active = lane === entry.id;
          const cnt = counts[entry.id] || 0;
          return (
            <button
              key={entry.id}
              onClick={() => setLane(entry.id)}
              className={`w-full flex items-center justify-between px-2.5 py-2 rounded-lg text-xs transition cursor-pointer ${
                active
                  ? 'bg-cyan-500/15 text-cyan-200 border border-cyan-500/30 font-medium'
                  : 'text-slate-300 hover:bg-slate-800/60 border border-transparent'
              }`}
            >
              <span className="flex items-center gap-2 truncate">
                {entry.dot && <span className={`w-2 h-2 rounded-full shrink-0 ${entry.dot}`} />}
                <span className="truncate">{entry.label}</span>
              </span>
              <span
                className={`font-mono text-[11px] px-1.5 py-0.5 rounded ${
                  active ? 'bg-cyan-500/25 text-cyan-100' : 'bg-slate-800 text-slate-400'
                }`}
              >
                {cnt}
              </span>
            </button>
          );
        })}

        <div className="mt-auto pt-4 border-t border-slate-800/80 space-y-2">
          <label className="flex items-center gap-2 px-2 text-xs text-slate-400 cursor-pointer">
            <input
              type="checkbox"
              checked={includeClosed}
              onChange={(e) => onToggleIncludeClosed(e.target.checked)}
              className="rounded border-slate-700 bg-slate-900 accent-cyan-500"
            />
            Show merged / closed
          </label>
          {onOpenShortcuts && (
            <button
              onClick={onOpenShortcuts}
              className="w-full flex items-center justify-between px-2.5 py-1.5 rounded-md text-[11px] font-mono text-slate-400 hover:text-cyan-200 hover:bg-slate-800/60 border border-slate-800/90 cursor-pointer"
            >
              <span className="inline-flex items-center gap-1.5">
                <Keyboard className="w-3.5 h-3.5" /> Shortcuts
              </span>
              <kbd className="px-1.5 py-0.2 rounded bg-slate-800 text-slate-300">?</kbd>
            </button>
          )}
        </div>
      </aside>

      {/* Center PR List */}
      <div className="flex-1 min-w-[340px] flex flex-col min-h-0 border-r border-slate-800/90 bg-[#0b101b]">
        {/* Search & Batch toolbar */}
        <div className="p-3 border-b border-slate-800/90 flex items-center gap-2 bg-[#0e1523]">
          <div className="relative flex-1">
            <Search className="w-3.5 h-3.5 text-slate-500 absolute left-2.5 top-1/2 -translate-y-1/2" />
            <input
              ref={searchInputRef}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder={
                showRepoBadge
                  ? 'Filter by repo, #PR, title, author, or file (/)...'
                  : 'Filter by #PR, title, author, or file (/)...'
              }
              className="w-full pl-8 pr-3 py-1.5 text-xs bg-[#0a0f18] border border-slate-800 rounded-md text-slate-200 placeholder:text-slate-500 focus:outline-none focus:border-cyan-500/50"
            />
          </div>
          <button
            disabled={isBatchRunning || filtered.length === 0}
            onClick={() =>
              onBatchTriage(
                selectedIds.size > 0
                  ? Array.from(selectedIds)
                  : filtered.filter((i) => i.pr.state === 'open').map((i) => i.pr.id)
              )
            }
            className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-md text-xs font-medium bg-cyan-500/15 hover:bg-cyan-500/25 text-cyan-200 border border-cyan-500/35 disabled:opacity-40 transition cursor-pointer shrink-0"
          >
            <Bot className={`w-3.5 h-3.5 ${isBatchRunning ? 'animate-pulse' : ''}`} />
            {selectedIds.size > 0
              ? `Triage Selected (${selectedIds.size})`
              : `Re-Triage View (${filtered.filter((i) => i.pr.state === 'open').length})`}
          </button>
        </div>

        {/* PR Cards */}
        <div className="flex-1 overflow-y-auto divide-y divide-slate-800/70">
          {filtered.length === 0 ? (
            <div className="p-8 text-center text-sm text-slate-500">
              No pull requests match this lane or filter.
            </div>
          ) : (
            filtered.map((item) => {
              const { pr, latest_triage } = item;
              const isSelected = selectedPrId === pr.id;
              const blockerFlags = pr.static_flags.filter((f) => f.severity === 'blocker').length;
              return (
                <div
                  key={pr.id}
                  onClick={() => onSelectPr(pr.id)}
                  className={`p-3.5 transition cursor-pointer ${
                    isSelected
                      ? 'bg-[#152033] border-l-2 border-l-cyan-400'
                      : 'hover:bg-[#111927] border-l-2 border-l-transparent'
                  }`}
                >
                  <div className="flex items-start gap-2.5">
                    <input
                      type="checkbox"
                      checked={selectedIds.has(pr.id)}
                      onClick={(e) => e.stopPropagation()}
                      onChange={() => onToggleSelect(pr.id)}
                      className="mt-1 rounded border-slate-700 bg-slate-900 accent-cyan-500 cursor-pointer"
                    />
                    <div className="flex-1 min-w-0 space-y-1.5">
                      <div className="flex items-center justify-between gap-2">
                        <div className="flex items-center gap-2 min-w-0">
                          {showRepoBadge && item.repo_full_name && (
                            <span className="px-1.5 py-0.5 text-[10px] font-mono rounded bg-slate-800 text-cyan-300 border border-slate-700 shrink-0">
                              {item.repo_full_name}
                            </span>
                          )}
                          <span className="font-mono text-xs text-slate-400 shrink-0">
                            #{pr.number}
                          </span>
                          {pr.state === 'merged' && (
                            <span className="inline-flex items-center gap-1 px-1.5 py-0.5 text-[10px] font-mono rounded bg-purple-500/20 text-purple-300 border border-purple-500/30">
                              <GitMerge className="w-3 h-3" /> merged
                            </span>
                          )}
                          {pr.state === 'closed' && (
                            <span className="px-1.5 py-0.5 text-[10px] font-mono rounded bg-slate-700 text-slate-300">
                              closed
                            </span>
                          )}
                          <h3 className="text-sm font-medium text-slate-100 truncate">
                            {pr.title}
                          </h3>
                        </div>
                        {latest_triage && <RiskBar score={latest_triage.risk_score} />}
                      </div>

                      <div className="flex items-center flex-wrap gap-1.5">
                        <CategoryBadge category={latest_triage?.category} compact />
                        <CiBadge status={pr.ci_status} />

                        {item.merge_preflight.safe_to_merge && (
                          <span className="inline-flex items-center gap-1 px-1.5 py-0.5 text-[11px] rounded bg-emerald-500/15 text-emerald-300 border border-emerald-500/30">
                            <Sparkles className="w-3 h-3" /> Safe Merge
                          </span>
                        )}

                        {item.needs_retriage && (
                          <span className="inline-flex items-center gap-1 px-1.5 py-0.5 text-[11px] rounded bg-sky-500/15 text-sky-300 border border-sky-500/30">
                            <RefreshCw className="w-3 h-3" /> New Commit
                          </span>
                        )}

                        {blockerFlags > 0 && (
                          <span className="inline-flex items-center gap-1 px-1.5 py-0.5 text-[11px] rounded bg-rose-500/15 text-rose-300 border border-rose-500/30">
                            <AlertTriangle className="w-3 h-3" /> {blockerFlags} blocker
                          </span>
                        )}

                        {item.collision_count > 0 && (
                          <span className="inline-flex items-center gap-1 px-1.5 py-0.5 text-[11px] rounded bg-orange-500/15 text-orange-300 border border-orange-500/30">
                            <GitCompare className="w-3 h-3" /> {item.collision_count} collision
                          </span>
                        )}

                        {item.gates_total > 0 && (
                          <span
                            className={`inline-flex items-center gap-1 px-1.5 py-0.5 text-[11px] font-mono rounded border ${
                              item.gates_required === 0
                                ? 'bg-emerald-500/10 text-emerald-300 border-emerald-500/30'
                                : 'bg-amber-500/10 text-amber-300 border-amber-500/30'
                            }`}
                          >
                            {item.gates_required === 0 ? (
                              <CheckCircle2 className="w-3 h-3" />
                            ) : (
                              <FlaskConical className="w-3 h-3" />
                            )}
                            Gates {item.gates_passed}/{item.gates_total}
                          </span>
                        )}
                      </div>

                      <div className="flex items-center justify-between text-[11px] text-slate-400 font-mono">
                        <span>
                          @{pr.author}
                          {pr.author_merged_prs === 0
                            ? ' · first-time'
                            : ` · ${pr.author_merged_prs} merged`}
                        </span>
                        <span className="inline-flex items-center gap-2">
                          {pr.comments_count > 0 && (
                            <span className="inline-flex items-center gap-0.5 text-slate-400">
                              <MessageSquare className="w-3 h-3" /> {pr.comments_count}
                            </span>
                          )}
                          <span>
                            <span className="text-emerald-400">+{pr.additions}</span>{' '}
                            <span className="text-rose-400">-{pr.deletions}</span> ·{' '}
                            {pr.changed_files_count}f
                          </span>
                        </span>
                      </div>
                    </div>
                  </div>
                </div>
              );
            })
          )}
        </div>
      </div>
    </div>
  );
}
