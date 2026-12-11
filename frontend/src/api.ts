import type {
  CliDetectionStatus,
  CollisionCluster,
  GithubAuthStatus,
  PrDashboardItem,
  PrDetailResponse,
  PrRelationship,
  ProviderConfig,
  PullRequest,
  ReplyDraft,
  Repository,
  ResolvedRuleset,
  RuleConflict,
  RulePack,
  TriageRun,
  ValidationGate,
  ValidationProfile,
} from './types';

async function request<T>(url: string, opts?: RequestInit): Promise<T> {
  const res = await fetch(url, {
    headers: { 'Content-Type': 'application/json', ...(opts?.headers || {}) },
    ...opts,
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) {
    throw new Error(data.error || `HTTP ${res.status}`);
  }
  return data as T;
}

export const api = {
  // System
  detectClis: () => request<{ clis: CliDetectionStatus[] }>('/api/system/clis'),
  getGithubAuth: () => request<GithubAuthStatus>('/api/system/github-auth'),
  saveGithubToken: (token: string) =>
    request<GithubAuthStatus>('/api/system/github-token', {
      method: 'POST',
      body: JSON.stringify({ token }),
    }),

  // Repos
  listRepos: () => request<{ repositories: Repository[] }>('/api/repos'),
  syncRepo: (owner: string, name: string, max_prs = 30) =>
    request<{ repository: Repository; synced_prs: number }>('/api/repos/sync', {
      method: 'POST',
      body: JSON.stringify({ owner, name, max_prs }),
    }),
  resetDemo: () => request<{ status: string }>('/api/repos/demo/reset', { method: 'POST' }),

  // PRs
  listPrs: (repoId: string, includeClosed = false) =>
    request<{ items: PrDashboardItem[] }>(
      `/api/repos/${encodeURIComponent(repoId)}/prs?include_closed=${includeClosed}`
    ),
  getPrDetail: (prId: string) =>
    request<PrDetailResponse>(`/api/prs/${encodeURIComponent(prId)}`),
  triagePr: (prId: string, providerId?: string) =>
    request<TriageRun>(`/api/prs/${encodeURIComponent(prId)}/triage`, {
      method: 'POST',
      body: JSON.stringify({ provider_id: providerId || null }),
    }),
  triageBatch: (repoId: string, prIds: string[], providerId?: string) =>
    request<{ job_id: string; requested: number; completed: number; errors: string[] }>(
      `/api/repos/${encodeURIComponent(repoId)}/triage-batch`,
      {
        method: 'POST',
        body: JSON.stringify({ pr_ids: prIds, provider_id: providerId || null }),
      }
    ),
  mergePr: (prId: string, mergeMethod = 'squash', force = false) =>
    request<{ status: string; message: string }>(`/api/prs/${encodeURIComponent(prId)}/merge`, {
      method: 'POST',
      body: JSON.stringify({ merge_method: mergeMethod, force }),
    }),
  closePr: (prId: string, comment?: string) =>
    request<{ status: string; message: string }>(`/api/prs/${encodeURIComponent(prId)}/close`, {
      method: 'POST',
      body: JSON.stringify({ comment: comment || null }),
    }),

  // Collisions
  getCollisions: (repoId: string) =>
    request<{
      relationships: PrRelationship[];
      clusters: CollisionCluster[];
      prs: PullRequest[];
      triages: Record<string, TriageRun>;
    }>(`/api/repos/${encodeURIComponent(repoId)}/collisions`),
  recomputeCollisions: (repoId: string) =>
    request<{
      relationships: PrRelationship[];
      clusters: CollisionCluster[];
      prs: PullRequest[];
      triages: Record<string, TriageRun>;
    }>(`/api/repos/${encodeURIComponent(repoId)}/collisions/recompute`, { method: 'POST' }),

  // Rules & Composable Packs
  listRulePacks: () => request<{ packs: RulePack[] }>('/api/rule-packs'),
  importRulePack: (yamlContent: string) =>
    request<RulePack>('/api/rule-packs/import', {
      method: 'POST',
      body: JSON.stringify({ yaml_content: yamlContent, source_kind: 'local' }),
    }),
  getRepoRules: (repoId: string) =>
    request<{ resolved: ResolvedRuleset; yaml: string; contributing_md: string }>(
      `/api/repos/${encodeURIComponent(repoId)}/rules`
    ),
  updateRepoRules: (repoId: string, yaml: string) =>
    request<{ resolved: ResolvedRuleset; yaml: string; contributing_md: string }>(
      `/api/repos/${encodeURIComponent(repoId)}/rules`,
      {
        method: 'PUT',
        body: JSON.stringify({ yaml }),
      }
    ),
  lintRepoRules: (repoId: string, providerId?: string) =>
    request<{ provider: string; semantic_conflicts: RuleConflict[] }>(
      `/api/repos/${encodeURIComponent(repoId)}/rules/lint`,
      {
        method: 'POST',
        body: JSON.stringify({ provider_id: providerId || null }),
      }
    ),

  // Validation Profiles & Gates
  listValidationProfiles: () =>
    request<{ profiles: ValidationProfile[] }>('/api/validation-profiles'),
  createValidationProfile: (payload: Partial<ValidationProfile>) =>
    request<ValidationProfile>('/api/validation-profiles', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  createGate: (prId: string, payload: Record<string, unknown>) =>
    request<ValidationGate>(`/api/prs/${encodeURIComponent(prId)}/gates`, {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  updateGate: (gateId: string, payload: Record<string, unknown>) =>
    request<ValidationGate>(`/api/gates/${encodeURIComponent(gateId)}`, {
      method: 'PUT',
      body: JSON.stringify(payload),
    }),
  deleteGate: (gateId: string) =>
    request<{ deleted: string }>(`/api/gates/${encodeURIComponent(gateId)}`, {
      method: 'DELETE',
    }),
  getGatesMarkdown: (prId: string) =>
    request<{ markdown: string }>(`/api/prs/${encodeURIComponent(prId)}/gates/markdown`),

  // Reply Drafts
  generateDraft: (prId: string, intent: string, providerId?: string, includeQuestions = true) =>
    request<ReplyDraft>(`/api/prs/${encodeURIComponent(prId)}/drafts/generate`, {
      method: 'POST',
      body: JSON.stringify({
        intent,
        provider_id: providerId || null,
        include_questions: includeQuestions,
      }),
    }),
  updateDraft: (draftId: string, bodyMarkdown: string) =>
    request<ReplyDraft>(`/api/drafts/${encodeURIComponent(draftId)}`, {
      method: 'PUT',
      body: JSON.stringify({ body_markdown: bodyMarkdown }),
    }),
  postDraft: (draftId: string) =>
    request<ReplyDraft>(`/api/drafts/${encodeURIComponent(draftId)}/post`, {
      method: 'POST',
    }),

  // Providers
  listProviders: () => request<{ providers: ProviderConfig[] }>('/api/providers'),
  upsertProvider: (payload: Partial<ProviderConfig>) =>
    request<ProviderConfig>('/api/providers', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  deleteProvider: (id: string) =>
    request<{ deleted: string }>(`/api/providers/${encodeURIComponent(id)}`, {
      method: 'DELETE',
    }),
  testProvider: (id: string) =>
    request<{ ok: boolean; message: string }>(`/api/providers/${encodeURIComponent(id)}/test`, {
      method: 'POST',
    }),
};
