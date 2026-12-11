import { useState } from 'react';
import { Database, FlaskConical, Plus } from 'lucide-react';
import { api } from '../api';
import type { ValidationProfile } from '../types';

export function ValidationProfilesView({
  profiles,
  onChanged,
  onNotify,
}: {
  profiles: ValidationProfile[];
  onChanged: () => void;
  onNotify: (msg: string, isError?: boolean) => void;
}) {
  const [showNew, setShowNew] = useState(false);
  const [key, setKey] = useState('');
  const [name, setName] = useState('');
  const [domain, setDomain] = useState('bioinformatics');
  const [gateType, setGateType] = useState('reference_dataset');
  const [datasetName, setDatasetName] = useState('');
  const [datasetUri, setDatasetUri] = useState('');
  const [criteria, setCriteria] = useState('');

  async function handleCreate() {
    if (!key.trim() || !name.trim()) return;
    try {
      await api.createValidationProfile({
        profile_key: key.trim(),
        name: name.trim(),
        domain,
        gate_type: gateType,
        description: criteria,
        default_dataset_name: datasetName,
        default_dataset_uri: datasetUri,
        default_acceptance_criteria: criteria,
      });
      setKey('');
      setName('');
      setDatasetName('');
      setDatasetUri('');
      setCriteria('');
      setShowNew(false);
      onChanged();
      onNotify(`Saved reusable validation profile "${key}".`);
    } catch (e: unknown) {
      onNotify(e instanceof Error ? e.message : 'Failed to create profile', true);
    }
  }

  return (
    <div className="h-full overflow-y-auto p-5 space-y-5 bg-[#0a0f18]">
      <div className="flex items-center justify-between flex-wrap gap-3">
        <div>
          <h2 className="text-base font-semibold text-slate-100 flex items-center gap-2">
            <FlaskConical className="w-4 h-4 text-cyan-400" />
            Reusable Validation Gate & Dataset Profiles
          </h2>
          <p className="text-xs text-slate-400">
            Define standard reference cohorts, Zenodo DOIs, SRA accessions, tolerance bounds, and
            memory budgets to attach to PRs in one click.
          </p>
        </div>
        <button
          onClick={() => setShowNew((v) => !v)}
          className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md text-xs font-semibold bg-cyan-500 hover:bg-cyan-400 text-slate-950 cursor-pointer"
        >
          <Plus className="w-3.5 h-3.5" />
          New Validation Profile
        </button>
      </div>

      {showNew && (
        <div className="p-4 rounded-xl border border-cyan-500/35 bg-[#111927] grid grid-cols-1 md:grid-cols-2 gap-3 text-xs">
          <input
            value={key}
            onChange={(e) => setKey(e.target.value)}
            placeholder="Profile key (e.g. bio-scrna-pbmc3k)"
            className="px-3 py-2 rounded bg-[#0b101b] border border-slate-700 text-slate-100"
          />
          <input
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="Display name (e.g. PBMC 3k Single-Cell Clustering Parity)"
            className="px-3 py-2 rounded bg-[#0b101b] border border-slate-700 text-slate-100"
          />
          <select
            value={domain}
            onChange={(e) => setDomain(e.target.value)}
            className="px-3 py-2 rounded bg-[#0b101b] border border-slate-700 text-slate-100"
          >
            <option value="bioinformatics">Bioinformatics</option>
            <option value="scientific">General Scientific</option>
            <option value="general">General OSS</option>
          </select>
          <select
            value={gateType}
            onChange={(e) => setGateType(e.target.value)}
            className="px-3 py-2 rounded bg-[#0b101b] border border-slate-700 text-slate-100"
          >
            <option value="reference_dataset">Reference Dataset</option>
            <option value="numerical_equivalence">Numerical Equivalence</option>
            <option value="benchmark_perf">Performance / Peak RSS</option>
            <option value="edge_case_suite">Edge-Case Suite</option>
            <option value="domain_signoff">Domain Sign-Off</option>
          </select>
          <input
            value={datasetName}
            onChange={(e) => setDatasetName(e.target.value)}
            placeholder="Default dataset name"
            className="px-3 py-2 rounded bg-[#0b101b] border border-slate-700 text-slate-100"
          />
          <input
            value={datasetUri}
            onChange={(e) => setDatasetUri(e.target.value)}
            placeholder="Dataset DOI / SRA / URL / repo://path"
            className="px-3 py-2 rounded bg-[#0b101b] border border-slate-700 text-slate-100"
          />
          <textarea
            value={criteria}
            onChange={(e) => setCriteria(e.target.value)}
            rows={2}
            placeholder="Default acceptance criteria..."
            className="md:col-span-2 px-3 py-2 rounded bg-[#0b101b] border border-slate-700 text-slate-100"
          />
          <div className="md:col-span-2 flex justify-end gap-2">
            <button
              onClick={() => setShowNew(false)}
              className="px-3 py-1.5 text-slate-400 cursor-pointer"
            >
              Cancel
            </button>
            <button
              onClick={handleCreate}
              className="px-4 py-1.5 rounded bg-cyan-500 hover:bg-cyan-400 text-slate-950 font-semibold cursor-pointer"
            >
              Save Profile
            </button>
          </div>
        </div>
      )}

      <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
        {profiles.map((p) => (
          <div
            key={p.id}
            className="p-4 rounded-xl border border-slate-800 bg-[#111927] space-y-2"
          >
            <div className="flex items-center justify-between gap-2">
              <code className="text-xs font-mono text-cyan-300">{p.profile_key}</code>
              <div className="flex items-center gap-1.5">
                <span className="text-[10px] font-mono uppercase px-1.5 py-0.5 rounded bg-slate-800 text-slate-300">
                  {p.domain}
                </span>
                <span className="text-[10px] font-mono px-1.5 py-0.5 rounded bg-amber-500/15 text-amber-300">
                  {p.gate_type}
                </span>
              </div>
            </div>
            <h3 className="text-sm font-semibold text-slate-100">{p.name}</h3>
            <p className="text-xs text-slate-400">{p.description}</p>
            {(p.default_dataset_name || p.default_dataset_uri) && (
              <div className="flex items-center gap-1.5 text-xs font-mono text-cyan-200 pt-1">
                <Database className="w-3.5 h-3.5 shrink-0 text-cyan-400" />
                <span className="truncate">
                  {p.default_dataset_name} {p.default_dataset_uri ? `(${p.default_dataset_uri})` : ''}
                </span>
              </div>
            )}
            <div className="text-xs text-slate-300 pt-1 border-t border-slate-800/80">
              <span className="text-slate-500">Acceptance: </span>
              {p.default_acceptance_criteria}
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
