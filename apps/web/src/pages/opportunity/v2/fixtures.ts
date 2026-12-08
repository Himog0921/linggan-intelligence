// Synthetic A5/A4 response shapes for API and page proofs.
import type { OpportunityDetail, PickCard, Rules, WeekPage, WhyFacts } from './types';

export const domainRef = '00000000-0000-4000-8000-000000000001';
const monday = '2026-12-07';

export const rules: Rules = {
  policyVersion: 'synthetic-policy', recentWindowDays: 30, sampleSmallThreshold: 3, voicesPerCard: 3,
  externalHitLikes: 200, ownHitReads: 5000, quota: 8, minExploration: 8, cooldownWeeks: 4, maturityDays: 7,
  rankRule: 'recent_new_desc_then_total_desc',
};

export function whyFacts(rank = 1): WhyFacts {
  return {
    demand: { recentNew: 0, total: null },
    gap: { kind: null, externalCount: null, externalTopLikes: null, ownCount: null, ownTopReads: null },
    feasible: { validAngles: null, anglesPending: true, draft: 'not_generated' },
    rank: { position: rank, quota: rules.quota, inQueue: false },
    backfill: null,
  };
}

export function pickCard(overrides: Partial<PickCard> = {}): PickCard {
  return {
    pickRef: 'synthetic-pick', problemRef: 'synthetic-problem', problem: '合成的用户问题', rank: 1, kind: null, status: 'awaiting_claim',
    total: null, recentNew: 0, works: null, sampleSmall: null, why: whyFacts(), owner: null, reads: null, backfill: false,
    lastPickedWeek: null, correction: null, draft: null, actions: ['claim', 'mark_wrong'], ...overrides,
  };
}

export function weekPageFixture(overrides: Partial<WeekPage> = {}): WeekPage {
  return {
    domain: { domainRef, name: 'ADHD' },
    week: { week: monday, weekLabel: '第 50 周', range: { start: monday, end: '2026-12-13' }, isCurrent: true,
      pickedAt: '2026-12-07T01:00:00Z', nextPickAt: '2026-12-13T16:00:00Z' },
    availableWeeks: [{ week: monday, weekLabel: '第 50 周' }, { week: '2026-11-30', weekLabel: '第 49 周' }],
    rules,
    data: { snapshotRef: 'synthetic-snapshot', asOf: '2026-12-07T01:00:00Z', state: 'ready' },
    weekStats: { validPicks: 1, quota: 8, claimed: 0, published: null, backfills: 0, shortfall: 0 },
    performance: { window: { start: '2026-11-16', end: '2026-12-13' },
      opportunity: { hits: null, published: null, hitRate: null, pendingMaturity: null },
      otherSources: { hits: null, published: null, hitRate: null, label: '外部爆款改写与我方复用' },
      weeks: [{ week: monday, weekLabel: '第 50 周', picked: 1, hit: null, publishedMiss: null, withdrawnUnpublished: null }] },
    autoProtection: { state: 'not_evaluable', reason: 'no_published_data' },
    handled: [], picks: [pickCard()], queue: [], ineligible: [], ineligibleTotal: 0,
    ...overrides,
  };
}

export function detailFixture(): OpportunityDetail {
  const card = pickCard();
  return {
    problemRef: card.problemRef, redirectedFrom: null, problem: card.problem, rules,
    data: { snapshotRef: 'synthetic-snapshot', asOf: '2026-12-07T01:00:00Z' },
    readouts: { total: null, recentNew: 0, works: null, externalAnswers: null },
    kind: null, sampleSmall: null, pick: card, why: card.why, voices: [], angles: [], existing: { external: null, own: null }, history: [],
  };
}
