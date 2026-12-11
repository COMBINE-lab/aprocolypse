import React from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  Clock,
  FlaskConical,
  GitCompare,
  Layers,
  ShieldAlert,
  Sparkles,
  XCircle,
} from 'lucide-react';
import type { TriageCategory } from '../types';

export const CATEGORY_META: Record<
  TriageCategory,
  { label: string; short: string; badgeClass: string; dotClass: string; icon: React.ReactNode }
> = {
  fast_track_safe: {
    label: 'Fast-Track Safe',
    short: 'Fast-Track',
    badgeClass: 'bg-emerald-500/15 text-emerald-300 border-emerald-500/30',
    dotClass: 'bg-emerald-400',
    icon: <Sparkles className="w-3.5 h-3.5" />,
  },
  likely_good_needs_validation: {
    label: 'Likely Good — Needs Validation',
    short: 'Needs Validation',
    badgeClass: 'bg-cyan-500/15 text-cyan-300 border-cyan-500/30',
    dotClass: 'bg-cyan-400',
    icon: <FlaskConical className="w-3.5 h-3.5" />,
  },
  behavioral_algorithmic_change: {
    label: 'Behavioral / Algorithmic',
    short: 'Algorithmic',
    badgeClass: 'bg-amber-500/15 text-amber-300 border-amber-500/30',
    dotClass: 'bg-amber-400',
    icon: <AlertTriangle className="w-3.5 h-3.5" />,
  },
  large_feature: {
    label: 'Large Feature / Arch',
    short: 'Large Feature',
    badgeClass: 'bg-violet-500/15 text-violet-300 border-violet-500/30',
    dotClass: 'bg-violet-400',
    icon: <Layers className="w-3.5 h-3.5" />,
  },
  duplicate_competing: {
    label: 'Duplicate / Competing',
    short: 'Competing',
    badgeClass: 'bg-orange-500/15 text-orange-300 border-orange-500/30',
    dotClass: 'bg-orange-400',
    icon: <GitCompare className="w-3.5 h-3.5" />,
  },
  policy_violation: {
    label: 'Policy / Integrity Violation',
    short: 'Policy Violation',
    badgeClass: 'bg-rose-500/15 text-rose-300 border-rose-500/30',
    dotClass: 'bg-rose-400',
    icon: <ShieldAlert className="w-3.5 h-3.5" />,
  },
};

export function CategoryBadge({
  category,
  compact = false,
}: {
  category?: TriageCategory | null;
  compact?: boolean;
}) {
  if (!category) {
    return (
      <span className="inline-flex items-center gap-1 px-2 py-0.5 text-xs rounded-full border border-slate-700 bg-slate-800/80 text-slate-400">
        Untriaged
      </span>
    );
  }
  const meta = CATEGORY_META[category];
  return (
    <span
      className={`inline-flex items-center gap-1.5 px-2 py-0.5 text-xs font-medium rounded-full border ${meta.badgeClass}`}
    >
      {meta.icon}
      <span>{compact ? meta.short : meta.label}</span>
    </span>
  );
}

export function CiBadge({ status }: { status: string }) {
  if (status === 'passing') {
    return (
      <span className="inline-flex items-center gap-1 text-xs text-emerald-400 font-mono">
        <CheckCircle2 className="w-3.5 h-3.5" />
        CI
      </span>
    );
  }
  if (status === 'failing') {
    return (
      <span className="inline-flex items-center gap-1 text-xs text-rose-400 font-mono">
        <XCircle className="w-3.5 h-3.5" />
        CI Fail
      </span>
    );
  }
  return (
    <span className="inline-flex items-center gap-1 text-xs text-slate-400 font-mono">
      <Clock className="w-3.5 h-3.5" />
      {status}
    </span>
  );
}

export function RiskBar({ score }: { score: number }) {
  const color =
    score >= 75
      ? 'bg-rose-500'
      : score >= 45
        ? 'bg-amber-400'
        : score >= 25
          ? 'bg-cyan-400'
          : 'bg-emerald-400';
  const text =
    score >= 75
      ? 'text-rose-300'
      : score >= 45
        ? 'text-amber-300'
        : score >= 25
          ? 'text-cyan-300'
          : 'text-emerald-300';
  return (
    <div className="flex items-center gap-2 min-w-[78px]">
      <div className="w-12 h-1.5 rounded-full bg-slate-800 overflow-hidden">
        <div className={`h-full rounded-full ${color}`} style={{ width: `${Math.min(100, Math.max(4, score))}%` }} />
      </div>
      <span className={`text-xs font-mono font-semibold ${text}`}>{score}</span>
    </div>
  );
}

export function SeverityPill({ severity }: { severity: string }) {
  const cls =
    severity === 'blocker' || severity === 'error'
      ? 'bg-rose-500/15 text-rose-300 border-rose-500/35'
      : severity === 'warn'
        ? 'bg-amber-500/15 text-amber-300 border-amber-500/35'
        : 'bg-slate-700/60 text-slate-300 border-slate-600/50';
  return (
    <span className={`inline-flex items-center px-1.5 py-0.5 text-[11px] font-mono uppercase rounded border ${cls}`}>
      {severity}
    </span>
  );
}

export function GateStatusPill({ status }: { status: string }) {
  const cls =
    status === 'passed'
      ? 'bg-emerald-500/15 text-emerald-300 border-emerald-500/30'
      : status === 'waived'
        ? 'bg-slate-700/60 text-slate-300 border-slate-600/50'
        : status === 'in_progress'
          ? 'bg-cyan-500/15 text-cyan-300 border-cyan-500/30'
          : 'bg-amber-500/15 text-amber-300 border-amber-500/30';
  return (
    <span className={`inline-flex items-center px-2 py-0.5 text-[11px] font-mono rounded-full border ${cls}`}>
      {status.replace('_', ' ')}
    </span>
  );
}
