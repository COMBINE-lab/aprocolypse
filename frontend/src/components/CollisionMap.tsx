import { useEffect, useMemo, useState } from 'react';
import { Award, GitCompare, RefreshCw, ArrowRight, FileCode2, AlertTriangle } from 'lucide-react';
import { api } from '../api';
import type { CollisionCluster, PrRelationship, PullRequest, TriageRun } from '../types';
import { CategoryBadge, CiBadge, RiskBar } from './Badges';

export function CollisionMap({
  repoId,
  onInspectPr,
  onRecomputed,
  onNotify,
}: {
  repoId: string;
  onInspectPr: (prId: string) => void;
  onRecomputed?: () => void;
  onNotify: (msg: string, isError?: boolean) => void;
}) {
  const [relationships, setRelationships] = useState<PrRelationship[]>([]);
  const [clusters, setClusters] = useState<CollisionCluster[]>([]);
  const [prs, setPrs] = useState<PullRequest[]>([]);
  const [triages, setTriages] = useState<Record<string, TriageRun>>({});
  const [selectedClusterId, setSelectedClusterId] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);

  async function load(recompute = false) {
    setLoading(true);
    try {
      const res = recompute
        ? await api.recomputeCollisions(repoId)
        : await api.getCollisions(repoId);
      setRelationships(res.relationships);
      setClusters(res.clusters);
      setPrs(res.prs);
      setTriages(res.triages);
      setSelectedClusterId((prev) => {
        if (res.clusters.length === 0) return null;
        if (prev && res.clusters.some((c) => c.id === prev)) return prev;
        return res.clusters[0].id;
      });
      if (recompute) {
        onRecomputed?.();
      }
    } catch (e: unknown) {
      onNotify(e instanceof Error ? e.message : 'Failed to load collision map', true);
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    setSelectedClusterId(null);
    load(false);
  }, [repoId]);

  const prById = useMemo(() => {
    const m = new Map<string, PullRequest>();
    for (const p of prs) m.set(p.id, p);
    return m;
  }, [prs]);

  // Compute clean circular/clustered node positions for the interactive SVG graph
  const graphNodes = useMemo(() => {
    const involvedIds = new Set<string>();
    for (const r of relationships) {
      involvedIds.add(r.source_pr_id);
      involvedIds.add(r.target_pr_id);
    }
    const ordered: string[] = [];
    for (const c of clusters) {
      for (const id of c.pr_ids) {
        if (!ordered.includes(id)) ordered.push(id);
      }
    }
    for (const id of involvedIds) {
      if (!ordered.includes(id)) ordered.push(id);
    }

    const width = 760;
    const height = 340;
    const positions = new Map<string, { x: number; y: number; clusterId?: string }>();
    const clusterCount = Math.max(1, clusters.length);

    clusters.forEach((c, cIdx) => {
      const cx = ((cIdx + 0.5) / clusterCount) * (width - 140) + 70;
      const cy = height / 2 + (cIdx % 2 === 0 ? -12 : 12);
      const radius = c.pr_ids.length <= 2 ? 75 : 95;
      c.pr_ids.forEach((id, nIdx) => {
        const angle = (2 * Math.PI * nIdx) / Math.max(1, c.pr_ids.length) - Math.PI / 2;
        positions.set(id, {
          x: cx + radius * Math.cos(angle),
          y: cy + radius * Math.sin(angle),
          clusterId: c.id,
        });
      });
    });

    return { width, height, positions, ordered };
  }, [clusters, relationships]);

  const activeCluster =
    clusters.find((c) => c.id === selectedClusterId) || clusters[0] || null;

  if (loading) {
    return (
      <div className="p-8 text-center text-sm text-slate-400">
        Computing PR collision & cluster graph...
      </div>
    );
  }

  return (
    <div className="h-full overflow-y-auto p-5 space-y-5 bg-[#0a0f18]">
      <div className="flex items-center justify-between flex-wrap gap-3">
        <div>
          <h2 className="text-base font-semibold text-slate-100 flex items-center gap-2">
            <GitCompare className="w-4 h-4 text-orange-400" />
            PR Collision & Relationship Map
          </h2>
          <p className="text-xs text-slate-400">
            Detects competing PRs solving the same issue, duplicate intent across agents, and file
            hotspots likely to cause merge conflicts.
          </p>
        </div>
        <button
          onClick={() => load(true)}
          className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md text-xs font-medium bg-slate-800 hover:bg-slate-700 text-slate-200 border border-slate-700 cursor-pointer"
        >
          <RefreshCw className="w-3.5 h-3.5" />
          Recompute Overlaps
        </button>
      </div>

      {clusters.length === 0 ? (
        <div className="p-10 text-center rounded-xl border border-slate-800 bg-[#111927] text-sm text-slate-400">
          No collisions or overlapping open PRs detected in this repository.
        </div>
      ) : (
        <>
          {/* Interactive SVG Network Graph */}
          <div className="rounded-xl border border-slate-800 bg-[#0d1421] p-4 space-y-3">
            <div className="flex items-center justify-between flex-wrap gap-2 text-xs">
              <span className="font-semibold text-slate-200">
                Active Collision Clusters ({clusters.length}) · Edges ({relationships.length})
              </span>
              <div className="flex items-center gap-4 text-[11px] font-mono">
                <span className="flex items-center gap-1.5 text-rose-300">
                  <span className="w-3 h-0.5 bg-rose-400 inline-block" /> same_issue
                </span>
                <span className="flex items-center gap-1.5 text-amber-300">
                  <span className="w-3 h-0.5 bg-amber-400 inline-block" /> duplicate_intent
                </span>
                <span className="flex items-center gap-1.5 text-cyan-300">
                  <span className="w-3 h-0.5 bg-cyan-400 inline-block" /> file_collision
                </span>
              </div>
            </div>

            <div className="w-full overflow-x-auto">
              <svg
                viewBox={`0 0 ${graphNodes.width} ${graphNodes.height}`}
                className="w-full max-w-4xl mx-auto h-[320px]"
              >
                {/* Edges */}
                {relationships.map((rel) => {
                  const a = graphNodes.positions.get(rel.source_pr_id);
                  const b = graphNodes.positions.get(rel.target_pr_id);
                  if (!a || !b) return null;
                  const stroke =
                    rel.kind === 'same_issue'
                      ? '#fb7185'
                      : rel.kind === 'duplicate_intent'
                        ? '#fbbf24'
                        : '#22d3ee';
                  const isActive =
                    activeCluster &&
                    activeCluster.pr_ids.includes(rel.source_pr_id) &&
                    activeCluster.pr_ids.includes(rel.target_pr_id);
                  return (
                    <g key={rel.id}>
                      <line
                        x1={a.x}
                        y1={a.y}
                        x2={b.x}
                        y2={b.y}
                        stroke={stroke}
                        strokeWidth={isActive ? 2.5 : 1.5}
                        strokeOpacity={isActive ? 0.9 : 0.45}
                        strokeDasharray={rel.kind === 'file_collision' ? '5 4' : undefined}
                      />
                    </g>
                  );
                })}

                {/* Nodes */}
                {graphNodes.ordered.map((prId) => {
                  const pos = graphNodes.positions.get(prId);
                  const pr = prById.get(prId);
                  if (!pos || !pr) return null;
                  const triage = triages[prId];
                  const isRecommended = clusters.some((c) => c.recommended_pr_id === prId);
                  const inSelected = activeCluster?.pr_ids.includes(prId);
                  const risk = triage?.risk_score ?? 50;
                  const ringColor = isRecommended
                    ? '#34d399'
                    : risk >= 75
                      ? '#fb7185'
                      : risk >= 45
                        ? '#fbbf24'
                        : '#38bdf8';

                  return (
                    <g
                      key={prId}
                      transform={`translate(${pos.x}, ${pos.y})`}
                      className="cursor-pointer"
                      onClick={() => {
                        if (pos.clusterId) setSelectedClusterId(pos.clusterId);
                      }}
                    >
                      <circle
                        r={inSelected ? 30 : 25}
                        fill="#111927"
                        stroke={ringColor}
                        strokeWidth={inSelected ? 3 : 2}
                      />
                      <text
                        textAnchor="middle"
                        dy="-2"
                        className="fill-slate-100 text-[12px] font-mono font-bold"
                      >
                        #{pr.number}
                      </text>
                      <text
                        textAnchor="middle"
                        dy="12"
                        className="fill-slate-400 text-[9px] font-mono"
                      >
                        +{pr.additions}/-{pr.deletions}
                      </text>
                      {isRecommended && (
                        <text
                          textAnchor="middle"
                          dy="-35"
                          className="fill-emerald-300 text-[10px] font-semibold"
                        >
                          ★ Best Candidate
                        </text>
                      )}
                    </g>
                  );
                })}
              </svg>
            </div>
          </div>

          {/* Cluster Selector Pills */}
          <div className="flex flex-wrap gap-2">
            {clusters.map((c) => {
              const active = activeCluster?.id === c.id;
              return (
                <button
                  key={c.id}
                  onClick={() => setSelectedClusterId(c.id)}
                  className={`px-3 py-2 rounded-lg text-xs border text-left transition cursor-pointer ${
                    active
                      ? 'bg-orange-500/15 border-orange-500/40 text-orange-100'
                      : 'bg-[#111927] border-slate-800 text-slate-300 hover:border-slate-700'
                  }`}
                >
                  <div className="font-semibold">{c.label}</div>
                  <div className="text-[11px] font-mono text-slate-400">
                    {c.pr_ids.length} PRs · {c.shared_files.length} shared file(s)
                  </div>
                </button>
              );
            })}
          </div>

          {/* Side-by-Side Competing PR Comparator */}
          {activeCluster && (
            <div className="rounded-xl border border-slate-800 bg-[#111927] p-4 space-y-4">
              <div className="flex items-start justify-between flex-wrap gap-3 border-b border-slate-800 pb-3">
                <div className="space-y-1">
                  <h3 className="text-sm font-semibold text-slate-100">
                    Side-by-Side Comparator — {activeCluster.label}
                  </h3>
                  <p className="text-xs text-emerald-300 flex items-center gap-1.5">
                    <Award className="w-3.5 h-3.5" />
                    Recommendation: {activeCluster.recommendation_reason}
                  </p>
                </div>
                <div className="flex flex-wrap gap-1.5">
                  {activeCluster.shared_files.map((sf) => (
                    <span
                      key={sf}
                      className="inline-flex items-center gap-1 px-2 py-0.5 rounded bg-[#0b101b] border border-slate-800 font-mono text-[11px] text-cyan-300"
                    >
                      <FileCode2 className="w-3 h-3" /> {sf}
                    </span>
                  ))}
                </div>
              </div>

              <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-3">
                {activeCluster.pr_ids.map((id) => {
                  const pr = prById.get(id);
                  if (!pr) return null;
                  const triage = triages[id];
                  const isWinner = activeCluster.recommended_pr_id === id;
                  const blockers = pr.static_flags.filter((f) => f.severity === 'blocker').length;
                  return (
                    <div
                      key={id}
                      className={`p-3.5 rounded-lg border flex flex-col justify-between gap-3 ${
                        isWinner
                          ? 'bg-emerald-950/20 border-emerald-500/40'
                          : 'bg-[#0b101b] border-slate-800'
                      }`}
                    >
                      <div className="space-y-2">
                        <div className="flex items-center justify-between gap-2">
                          <span className="font-mono text-xs font-bold text-cyan-300">
                            PR #{pr.number}
                          </span>
                          {isWinner && (
                            <span className="px-2 py-0.5 text-[10px] font-semibold rounded-full bg-emerald-500/20 text-emerald-300 border border-emerald-500/35">
                              Recommended Winner
                            </span>
                          )}
                        </div>
                        <div className="text-xs font-medium text-slate-100 leading-snug">
                          {pr.title}
                        </div>
                        <div className="flex items-center gap-2 flex-wrap">
                          <CategoryBadge category={triage?.category} compact />
                          <CiBadge status={pr.ci_status} />
                          {triage && <RiskBar score={triage.risk_score} />}
                        </div>
                        <div className="text-[11px] font-mono text-slate-400 space-y-0.5">
                          <div>
                            Author: @{pr.author} ({pr.author_merged_prs} prior merged)
                          </div>
                          <div>
                            Diff: <span className="text-emerald-400">+{pr.additions}</span>{' '}
                            <span className="text-rose-400">-{pr.deletions}</span> ({pr.changed_files_count}{' '}
                            files)
                          </div>
                          {blockers > 0 && (
                            <div className="text-rose-300 flex items-center gap-1">
                              <AlertTriangle className="w-3 h-3" /> {blockers} static scientific
                              blocker(s)
                            </div>
                          )}
                        </div>
                        {triage && (
                          <p className="text-xs text-slate-300 leading-relaxed pt-1">
                            {triage.summary}
                          </p>
                        )}
                      </div>

                      <button
                        onClick={() => onInspectPr(pr.id)}
                        className="w-full inline-flex items-center justify-center gap-1.5 px-3 py-1.5 rounded-md text-xs font-medium bg-slate-800 hover:bg-slate-700 text-slate-100 border border-slate-700 cursor-pointer"
                      >
                        Inspect PR #{pr.number}
                        <ArrowRight className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  );
                })}
              </div>
            </div>
          )}
        </>
      )}
    </div>
  );
}
