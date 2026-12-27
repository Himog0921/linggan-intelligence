import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { SourceJudgment } from './SourceJudgment';

afterEach(() => vi.unstubAllGlobals());

it('写案打开时只对照材料当时和当前的判定，不拿现行借法覆盖旧判断', async () => {
  const summary = (id: string, tier: string) => ({
    state: 'mapped', work_ref: { profile_ref: 'source', evaluation_ref: id, origin_domain_ref: 'domain', identity_state: 'external', allowed_use: 'content' },
    evaluation: { rule_revision_ref: 'rule', evaluated_at: '2026-12-10T01:00:00Z', reason_codes: [], featured: true, external_tier: tier },
    study_preview: { state: 'missing' }, my_state: { bookmarked: false, pinned_evaluation_ref: 'original' },
  });
  const request = vi.fn(async (url: string, init: RequestInit) => {
    if (url === '/api/local/auth/session') return Response.json({ member: { ref: 'operator' } });
    expect(url).toBe('/api/insights/work-summaries');
    expect(JSON.parse(String(init.body))).toEqual({ domain_ref: 'domain', subjects: [
      { key: 'card', source_kind: 'plan_material', subject_ref: 'card', plan_ref: 'plan' },
    ] });
    return Response.json({ domain_ref: 'domain', items: { card: {
      ...summary('today', 'high_discussion'), pinned_summary: summary('original', 'regular_sample'),
    } } });
  });
  vi.stubGlobal('fetch', request);
  render(<QueryClientProvider client={new QueryClient()}>
    <SourceJudgment domain="domain" id="card" profile="source" plan="plan" evaluation="original"/>
  </QueryClientProvider>);
  expect(await screen.findByText(/当时的判断/)).toHaveTextContent('普通样本');
  expect(screen.getByText(/当前判定/)).toHaveTextContent('平台高评');
  expect(request).toHaveBeenCalledTimes(2);
});
