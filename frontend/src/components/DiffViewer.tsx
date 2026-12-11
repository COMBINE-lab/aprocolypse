import { useState } from 'react';
import { AlertTriangle, FileCode2 } from 'lucide-react';
import type { PrFileDiff, StaticFlag } from '../types';
import { SeverityPill } from './Badges';

export function DiffViewer({
  files,
  flags,
}: {
  files: PrFileDiff[];
  flags: StaticFlag[];
}) {
  const [selectedPath, setSelectedPath] = useState<string>(files[0]?.path || '');
  const activeFile = files.find((f) => f.path === selectedPath) || files[0];

  const flagsByFile = new Map<string, StaticFlag[]>();
  for (const f of flags) {
    if (f.file) {
      const list = flagsByFile.get(f.file) || [];
      list.push(f);
      flagsByFile.set(f.file, list);
    }
  }

  if (files.length === 0) {
    return (
      <div className="p-6 text-sm text-slate-400 border border-slate-800 rounded-lg bg-[#0d1421]">
        No file diffs stored for this pull request.
      </div>
    );
  }

  const activeFlags = activeFile ? flagsByFile.get(activeFile.path) || [] : [];

  return (
    <div className="space-y-3">
      {/* File pills */}
      <div className="flex flex-wrap gap-1.5">
        {files.map((file) => {
          const fFlags = flagsByFile.get(file.path) || [];
          const hasBlocker = fFlags.some((fl) => fl.severity === 'blocker');
          const isSelected = activeFile?.path === file.path;
          return (
            <button
              key={file.path}
              onClick={() => setSelectedPath(file.path)}
              className={`flex items-center gap-1.5 px-2.5 py-1.5 rounded-md text-xs font-mono border transition cursor-pointer ${
                isSelected
                  ? 'bg-cyan-500/15 border-cyan-500/40 text-cyan-200'
                  : 'bg-[#111927] border-slate-800 text-slate-300 hover:border-slate-700'
              }`}
            >
              <FileCode2 className="w-3.5 h-3.5 text-slate-400" />
              <span>{file.path}</span>
              <span className="text-emerald-400">+{file.additions}</span>
              <span className="text-rose-400">-{file.deletions}</span>
              {fFlags.length > 0 && (
                <span
                  className={`ml-1 px-1 rounded text-[10px] font-bold ${
                    hasBlocker
                      ? 'bg-rose-500/30 text-rose-200'
                      : 'bg-amber-500/30 text-amber-200'
                  }`}
                >
                  {fFlags.length}
                </span>
              )}
            </button>
          );
        })}
      </div>

      {/* Inline static flags for selected file */}
      {activeFlags.length > 0 && (
        <div className="space-y-2">
          {activeFlags.map((fl, i) => (
            <div
              key={`${fl.code}-${i}`}
              className={`p-3 rounded-lg border text-xs flex items-start gap-2.5 ${
                fl.severity === 'blocker'
                  ? 'bg-rose-950/35 border-rose-500/35 text-rose-100'
                  : 'bg-amber-950/30 border-amber-500/30 text-amber-100'
              }`}
            >
              <AlertTriangle className="w-4 h-4 shrink-0 mt-0.5 text-rose-400" />
              <div className="space-y-1">
                <div className="flex items-center gap-2 flex-wrap">
                  <SeverityPill severity={fl.severity} />
                  {fl.analysis_source && (
                    <span className="font-mono text-[10px] px-1.5 py-0.5 rounded bg-cyan-500/15 text-cyan-200 border border-cyan-500/30 uppercase">
                      {fl.analysis_source}
                    </span>
                  )}
                  <span className="font-semibold">{fl.title}</span>
                  {fl.rule_hint && (
                    <span className="font-mono text-[11px] text-slate-400">
                      → {fl.rule_hint}
                    </span>
                  )}
                </div>
                <p className="text-slate-300">{fl.evidence}</p>
              </div>
            </div>
          ))}
        </div>
      )}

      {/* Patch view */}
      {activeFile && (
        <div className="rounded-lg border border-slate-800 bg-[#0b101b] overflow-hidden">
          <div className="px-3 py-2 border-b border-slate-800 bg-[#111927] flex items-center justify-between text-xs font-mono">
            <span className="text-slate-200">{activeFile.path}</span>
            <span className="text-slate-400 uppercase text-[11px]">{activeFile.status}</span>
          </div>
          <pre className="p-3 overflow-x-auto text-xs leading-relaxed font-mono">
            {activeFile.patch ? (
              activeFile.patch.split('\n').map((line, idx) => {
                let cls = 'text-slate-300';
                if (line.startsWith('@@')) {
                  cls = 'text-cyan-400 bg-cyan-950/30 block -mx-3 px-3';
                } else if (line.startsWith('+') && !line.startsWith('+++')) {
                  cls = 'text-emerald-300 bg-emerald-950/35 block -mx-3 px-3';
                } else if (line.startsWith('-') && !line.startsWith('---')) {
                  cls = 'text-rose-300 bg-rose-950/35 block -mx-3 px-3';
                }
                return (
                  <span key={idx} className={`${cls} whitespace-pre`}>
                    {line || ' '}
                    {'\n'}
                  </span>
                );
              })
            ) : (
              <span className="text-slate-500">Binary or truncated patch.</span>
            )}
          </pre>
        </div>
      )}
    </div>
  );
}
