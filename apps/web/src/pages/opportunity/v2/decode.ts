import { bool, field, list, num, obj, ShapeError, str, type Json } from '../../../shared/decode';
import type {
  Actor,
  BucketCounts,
  BucketSummary,
  CommandReceipt,
  FallbackSourceKind,
  ManualSeedRecord,
  MentionedWork,
  OpportunityDetail,
  PickAction,
  PickCard,
  Rules,
  SourceCounts,
  SourcePage,
  TopicItemDetail,
  TopicPoolPolicy,
  TopicSourceKind,
  Voice,
  WeekPage,
  WhyFacts,
} from './types';

const kinds = ['unanswered', 'weakly_answered', 'external_hit_adaptable', 'own_hit_reusable'] as const;
const sourceKinds: readonly TopicSourceKind[] = ['own_hit', 'external_hit', 'comment_problem', 'manual_seed'];
const fallbackKinds: readonly FallbackSourceKind[] = ['own_hit', 'external_hit', 'comment_problem'];
const statuses = ['awaiting_claim', 'writing', 'published', 'hit', 'miss', 'withdrawn'] as const;
const corrections = ['wrong_merge', 'not_target_audience', 'angle_unfit', 'recently_done', 'other'] as const;
const ineligible = ['cooling_down', 'guardrail_blocked', 'no_valid_angle', 'no_live_voice', 'handed_to_reuse', 'below_threshold', 'no_readable_material'] as const;
const answerStatuses = ['direct', 'partial', 'not_applicable', 'unmatched', 'unknown'] as const;
const actions: readonly PickAction[] = ['claim', 'open_draft', 'mark_wrong', 'record_wrong', 'undo'];

function choice<const T extends string>(row: Json, key: string, values: readonly T[]): T {
  const value = str(row, key);
  const match = values.find(item => item === value);
  if (match === undefined) throw new ShapeError(key);
  return match;
}

function nullable<T>(row: Json, key: string, read: (row: Json, key: string) => T): T | null {
  return field(row, key) === null ? null : read(row, key);
}

function nullableObject<T>(row: Json, key: string, read: (row: Json) => T): T | null {
  return nullable(row, key, (record, name) => read(obj(record, name)));
}

const count = (row: Json, key: string) => nullable(row, key, num);
const text = (row: Json, key: string) => nullable(row, key, str);
const kind = (row: Json, key: string) => nullable(row, key, (record, name) => choice(record, name, kinds));
const reason = (row: Json, key: string) => choice(row, key, corrections);
const range = (row: Json) => ({ start: str(row, 'start'), end: str(row, 'end') });
const weekLabel = (row: Json) => ({ week: str(row, 'week'), weekLabel: str(row, 'weekLabel') });
const owner = (row: Json) => ({ memberRef: str(row, 'memberRef'), displayName: str(row, 'displayName') });
const actor = (row: Json): Actor => choice(row, 'type', ['system', 'human']) === 'system'
  ? { type: 'system' } : { type: 'human', ...owner(row) };
const author = (row: Json) => ({ creatorId: str(row, 'creatorId'), name: text(row, 'name') });
const commentRef = (row: Json) => ({ contentRef: str(row, 'contentRef'), commentExternalId: str(row, 'commentExternalId') });

function rules(row: Json): Rules {
  return {
    policyVersion: str(row, 'policyVersion'), recentWindowDays: num(row, 'recentWindowDays'),
    sampleSmallThreshold: num(row, 'sampleSmallThreshold'), voicesPerCard: num(row, 'voicesPerCard'),
    externalHitLikes: count(row, 'externalHitLikes'), ownHitReads: count(row, 'ownHitReads'), quota: num(row, 'quota'),
    minExploration: num(row, 'minExploration'), cooldownWeeks: count(row, 'cooldownWeeks'), maturityDays: num(row, 'maturityDays'),
    rankRule: choice(row, 'rankRule', ['recent_new_desc_then_total_desc']),
  };
}

function demand(row: Json) {
  return { recentNew: count(row, 'recentNew'), total: count(row, 'total') };
}

function why(row: Json): WhyFacts {
  const gap = obj(row, 'gap');
  const feasible = obj(row, 'feasible');
  const rank = obj(row, 'rank');
  return {
    demand: demand(obj(row, 'demand')),
    gap: { kind: kind(gap, 'kind'), externalCount: count(gap, 'externalCount'), externalTopLikes: count(gap, 'externalTopLikes'),
      ownCount: count(gap, 'ownCount'), ownTopReads: count(gap, 'ownTopReads') },
    feasible: { validAngles: count(feasible, 'validAngles'), anglesPending: bool(feasible, 'anglesPending'),
      draft: choice(feasible, 'draft', ['passed', 'blocked', 'not_generated']) },
    rank: { position: count(rank, 'position'), quota: num(rank, 'quota'), inQueue: bool(rank, 'inQueue') },
    backfill: nullableObject(row, 'backfill', item => ({
      replacedPickRef: str(item, 'replacedPickRef'), replacedProblem: str(item, 'replacedProblem'), replacedRank: num(item, 'replacedRank'),
      cause: choice(item, 'cause', ['marked_wrong', 'guardrail_blocked']), reason: nullable(item, 'reason', reason), note: text(item, 'note'),
    })),
  };
}

function bucketCounts(row: Json): BucketCounts {
  return {
    ownHit: num(row, 'ownHit'),
    externalHit: num(row, 'externalHit'),
    commentProblem: num(row, 'commentProblem'),
  };
}

function sourceCounts(row: Json): SourceCounts {
  return {
    ...bucketCounts(row),
    manualSeed: num(row, 'manualSeed'),
  };
}

export function topicPoolPolicy(row: Json): TopicPoolPolicy {
  const order = field(row, 'fallbackOrder');
  if (!Array.isArray(order) || order.length !== 3) throw new ShapeError('fallbackOrder');
  const parsed = order.map((item: unknown) => choice({ item }, 'item', fallbackKinds));
  return {
    version: num(row, 'version'),
    weeklyQuota: num(row, 'weeklyQuota'),
    ownHitPct: num(row, 'ownHitPct'),
    externalHitPct: num(row, 'externalHitPct'),
    commentProblemPct: num(row, 'commentProblemPct'),
    ownHitMinViews: num(row, 'ownHitMinViews'),
    externalHitMinLikes: num(row, 'externalHitMinLikes'),
    cooldownWeeks: num(row, 'cooldownWeeks'),
    fallbackOrder: [parsed[0]!, parsed[1]!, parsed[2]!],
  };
}

function bucketSummary(row: Json): BucketSummary {
  return {
    policyVersionNo: num(row, 'policyVersionNo'),
    targets: bucketCounts(obj(row, 'targets')),
    directPicked: bucketCounts(obj(row, 'directPicked')),
    fallbackPicked: bucketCounts(obj(row, 'fallbackPicked')),
    manualPicked: num(row, 'manualPicked'),
    shortfalls: bucketCounts(obj(row, 'shortfalls')),
    available: bucketCounts(obj(row, 'available')),
  };
}

export function manualSeedRecord(row: Json): ManualSeedRecord {
  return {
    seedRef: str(row, 'seedRef'),
    domainRef: str(row, 'domainRef'),
    title: str(row, 'title'),
    angle: text(row, 'angle'),
    referenceUrl: text(row, 'referenceUrl'),
    note: text(row, 'note'),
    priorityWeek: text(row, 'priorityWeek'),
    createdByMemberRef: str(row, 'createdByMemberRef'),
    createdByName: str(row, 'createdByName'),
    createdAt: str(row, 'createdAt'),
    withdrawn: bool(row, 'withdrawn'),
  };
}

function pick(row: Json): PickCard {
  const values = field(row, 'actions');
  if (!Array.isArray(values)) throw new ShapeError('actions');
  const rawMeta = 'sourceMeta' in row ? field(row, 'sourceMeta') : undefined;
  const sourceMeta = rawMeta === undefined ? undefined : rawMeta === null ? null : obj(row, 'sourceMeta');
  return {
    pickRef: str(row, 'pickRef'),
    ...('sourceKind' in row ? { sourceKind: choice(row, 'sourceKind', sourceKinds) } : {}),
    ...('sourceRef' in row ? { sourceRef: str(row, 'sourceRef') } : {}),
    ...(sourceMeta !== undefined ? { sourceMeta } : {}),
    ...('fallbackFrom' in row ? { fallbackFrom: nullable(row, 'fallbackFrom', (r, k) => choice(r, k, fallbackKinds)) } : {}),
    problemRef: str(row, 'problemRef'), problem: str(row, 'problem'), rank: count(row, 'rank'),
    status: choice(row, 'status', statuses), kind: kind(row, 'kind'), ...demand(row), works: count(row, 'works'),
    sampleSmall: nullable(row, 'sampleSmall', bool), why: why(obj(row, 'why')), owner: nullableObject(row, 'owner', owner),
    ...('owners' in row ? { owners: list(row, 'owners', owner) } : {}),
    ...('claimedByMe' in row ? { claimedByMe: bool(row, 'claimedByMe') } : {}),
    reads: count(row, 'reads'), backfill: bool(row, 'backfill'), lastPickedWeek: text(row, 'lastPickedWeek'),
    correction: nullableObject(row, 'correction', item => {
      if (!bool(item, 'undoable')) throw new ShapeError('undoable');
      return { decisionRef: str(item, 'decisionRef'), kind: choice(item, 'kind', ['recorded_wrong']), reason: reason(item, 'reason'), undoable: true };
    }),
    draft: nullableObject(row, 'draft', item => ({ creationIdeaRef: str(item, 'creationIdeaRef'), creationWorkRef: text(item, 'creationWorkRef') })),
    actions: values.map((action: unknown) => choice({ action }, 'action', actions)),
  };
}

function protection(row: Json): WeekPage['autoProtection'] {
  const state = choice(row, 'state', ['not_triggered', 'not_evaluable', 'triggered']);
  if (state === 'not_triggered') return { state };
  if (state === 'not_evaluable') return { state, reason: choice(row, 'reason', ['no_published_data', 'below_min_published', 'waiting_for_second_week']) };
  return { state, triggeredAt: str(row, 'triggeredAt'), rule: choice(row, 'rule', ['gap_10pp_two_weeks', 'zero_hits_15']), detail: str(row, 'detail') };
}

export function weekPage(row: Json): WeekPage {
  const domain = obj(row, 'domain');
  const week = obj(row, 'week');
  const data = obj(row, 'data');
  const stats = obj(row, 'weekStats');
  return {
    domain: { domainRef: str(domain, 'domainRef'), name: str(domain, 'name') },
    week: { ...weekLabel(week), range: range(obj(week, 'range')), isCurrent: bool(week, 'isCurrent'), pickedAt: text(week, 'pickedAt'), nextPickAt: str(week, 'nextPickAt') },
    availableWeeks: list(row, 'availableWeeks', weekLabel), rules: rules(obj(row, 'rules')),
    ...('policy' in row && field(row, 'policy') !== null ? { policy: topicPoolPolicy(obj(row, 'policy')) } : {}),
    ...('bucketSummary' in row ? { bucketSummary: nullableObject(row, 'bucketSummary', bucketSummary) } : {}),
    data: { snapshotRef: text(data, 'snapshotRef'), asOf: text(data, 'asOf'), state: choice(data, 'state', ['ready', 'refreshing', 'unavailable']),
      ...('reason' in data ? { reason: str(data, 'reason') } : {}) },
    weekStats: { validPicks: num(stats, 'validPicks'), quota: num(stats, 'quota'), claimed: num(stats, 'claimed'), published: count(stats, 'published'),
      backfills: num(stats, 'backfills'), shortfall: num(stats, 'shortfall'),
      ...('bySource' in stats && field(stats, 'bySource') !== null ? { bySource: sourceCounts(obj(stats, 'bySource')) } : {}) },
    performance: performance(obj(row, 'performance')), autoProtection: protection(obj(row, 'autoProtection')),
    handled: list(row, 'handled', item => ({
      decisionRef: str(item, 'decisionRef'), at: str(item, 'at'), kind: choice(item, 'kind', ['guardrail_blocked', 'marked_wrong', 'recorded_wrong', 'backfilled', 'undone']),
      problem: str(item, 'problem'), rank: count(item, 'rank'), actor: actor(obj(item, 'actor')), backfillProblem: text(item, 'backfillProblem'),
      backfillDecisionRef: 'backfillDecisionRef' in item ? text(item, 'backfillDecisionRef') : null,
      reason: nullable(item, 'reason', reason), undoable: bool(item, 'undoable'),
    })),
    picks: list(row, 'picks', pick),
    queue: list(row, 'queue', item => ({
      ...('sourceKind' in item ? { sourceKind: choice(item, 'sourceKind', sourceKinds) } : {}),
      ...('sourceRef' in item ? { sourceRef: str(item, 'sourceRef') } : {}),
      ...('sourceMeta' in item ? { sourceMeta: nullableObject(item, 'sourceMeta', record => record) } : {}),
      problemRef: str(item, 'problemRef'), problem: str(item, 'problem'), rank: num(item, 'rank'), ...demand(item),
      nextBackfill: bool(item, 'nextBackfill'),
    })),
    ineligible: list(row, 'ineligible', item => ({
      ...('sourceKind' in item ? { sourceKind: choice(item, 'sourceKind', sourceKinds) } : {}),
      ...('sourceRef' in item ? { sourceRef: str(item, 'sourceRef') } : {}),
      problemRef: str(item, 'problemRef'), problem: str(item, 'problem'),
      reason: choice(item, 'reason', ineligible), until: text(item, 'until'),
    })),
    ineligibleTotal: num(row, 'ineligibleTotal'),
  };
}

function performance(row: Json): WeekPage['performance'] {
  const opportunity = obj(row, 'opportunity');
  const other = obj(row, 'otherSources');
  const rates = (item: Json) => ({ hits: count(item, 'hits'), published: count(item, 'published'), hitRate: count(item, 'hitRate') });
  const sourceRates = (item: Json) => ({ ...rates(item), pendingMaturity: count(item, 'pendingMaturity') });
  const bySource = 'bySource' in row && field(row, 'bySource') !== null ? obj(row, 'bySource') : null;
  return {
    window: range(obj(row, 'window')), opportunity: sourceRates(opportunity),
    otherSources: { ...rates(other), label: str(other, 'label') },
    ...(bySource ? {
      bySource: {
        ownHit: sourceRates(obj(bySource, 'ownHit')),
        externalHit: sourceRates(obj(bySource, 'externalHit')),
        commentProblem: sourceRates(obj(bySource, 'commentProblem')),
        manualSeed: sourceRates(obj(bySource, 'manualSeed')),
      },
    } : {}),
    weeks: list(row, 'weeks', item => ({ ...weekLabel(item), picked: count(item, 'picked'), hit: count(item, 'hit'),
      publishedMiss: count(item, 'publishedMiss'), withdrawnUnpublished: count(item, 'withdrawnUnpublished') })),
  };
}

export function voice(row: Json): Voice {
  const work = obj(row, 'work');
  const result = { commentRef: commentRef(obj(row, 'commentRef')), text: text(row, 'text'), likes: count(row, 'likes'),
    commentedOn: text(row, 'commentedOn'), timeBasis: nullable(row, 'timeBasis', (record, key) => choice(record, key, ['platform', 'first_observed'])),
    work: { workRef: str(work, 'workRef'), title: text(work, 'title') }, tombstone: bool(row, 'tombstone') };
  if (result.tombstone && (result.text !== null || result.likes !== null)) throw new ShapeError('tombstone');
  return result;
}

function judgment(row: Json) {
  return { status: choice(row, 'status', answerStatuses), source: choice(row, 'source', ['ai', 'human']) };
}

export function mentionedWork(row: Json): MentionedWork {
  return { workRef: str(row, 'workRef'), title: text(row, 'title'), author: author(obj(row, 'author')), likes: count(row, 'likes'),
    mentioners: count(row, 'mentioners'), answer: nullableObject(row, 'answer', judgment) };
}

export function opportunityDetail(row: Json): OpportunityDetail {
  const data = obj(row, 'data');
  const readouts = obj(row, 'readouts');
  const existing = obj(row, 'existing');
  return {
    week: str(row, 'week'), problemRef: str(row, 'problemRef'), redirectedFrom: text(row, 'redirectedFrom'), problem: str(row, 'problem'),
    rules: rules(obj(row, 'rules')), data: { snapshotRef: str(data, 'snapshotRef'), asOf: str(data, 'asOf') },
    readouts: { ...demand(readouts), works: count(readouts, 'works'), externalAnswers: count(readouts, 'externalAnswers') },
    kind: kind(row, 'kind'), sampleSmall: nullable(row, 'sampleSmall', bool), pick: nullableObject(row, 'pick', pick), why: why(obj(row, 'why')),
    voices: list(row, 'voices', voice),
    angles: list(row, 'angles', item => {
      const citation = obj(item, 'citation');
      const quote = text(citation, 'quote');
      const tombstone = bool(citation, 'tombstone');
      if (tombstone && quote !== null) throw new ShapeError('citation.tombstone');
      return { angleRef: str(item, 'angleRef'), title: str(item, 'title'), rationale: str(item, 'rationale'),
        citation: { commentRef: commentRef(obj(citation, 'commentRef')), quote, tombstone }, adoptedByDraft: bool(item, 'adoptedByDraft') };
    }),
    existing: {
      external: nullable(existing, 'external', (record, key) => list(record, key, item => ({
        workRef: str(item, 'workRef'), title: text(item, 'title'), author: author(obj(item, 'author')), likes: count(item, 'likes'),
        ...judgment(item), excerpt: text(item, 'excerpt'), disputable: bool(item, 'disputable'),
      }))),
      own: nullable(existing, 'own', (record, key) => list(record, key, item => ({
        publicationRef: str(item, 'publicationRef'), title: text(item, 'title'), week: text(item, 'week'), reads: count(item, 'reads'),
      }))),
    },
    history: list(row, 'history', item => ({ ...weekLabel(item), pickRef: str(item, 'pickRef'), status: choice(item, 'status', statuses), reads: count(item, 'reads'),
      corrections: list(item, 'corrections', event => ({ decisionRef: str(event, 'decisionRef'), kind: choice(event, 'kind', ['marked_wrong', 'recorded_wrong']),
        reason: reason(event, 'reason'), at: str(event, 'at'), undone: bool(event, 'undone') })) })),
  };
}

export function sourcePage<T>(row: Json, parse: (item: Json) => T): SourcePage<T> {
  const info = obj(row, 'page');
  const nextCursor = text(info, 'nextCursor');
  const hasMore = bool(info, 'hasMore');
  if (hasMore !== (nextCursor !== null)) throw new ShapeError('nextCursor');
  return { items: list(row, 'items', parse), total: num(row, 'total'),
    page: { limit: num(info, 'limit'), hasMore, nextCursor, asOf: str(info, 'asOf'), restarted: bool(info, 'restarted') },
    ...('redirectedFrom' in row ? { redirectedFrom: str(row, 'redirectedFrom') } : {}) };
}

export function commandReceipt(row: Json): CommandReceipt {
  return {
    requestRef: str(row, 'requestRef'), outcome: choice(row, 'outcome', ['applied', 'rejected']),
    code: text(row, 'code'), decisionRef: text(row, 'decisionRef'), actor: actor(obj(row, 'actor')),
    pick: nullableObject(row, 'pick', pick),
    backfill: nullableObject(row, 'backfill', item => ({
      pickRef: str(item, 'pickRef'), problemRef: str(item, 'problemRef'),
      ...('sourceKind' in item ? { sourceKind: choice(item, 'sourceKind', sourceKinds) } : {}),
      ...('sourceRef' in item ? { sourceRef: str(item, 'sourceRef') } : {}),
      problem: str(item, 'problem'), rank: num(item, 'rank'),
    })),
    shortfall: bool(row, 'shortfall'), effectiveWeek: text(row, 'effectiveWeek'),
  };
}

export function topicItemDetail(row: Json): TopicItemDetail {
  const domain = obj(row, 'domain');
  const data = obj(row, 'data');
  return {
    domain: { domainRef: str(domain, 'domainRef'), name: str(domain, 'name') },
    week: str(row, 'week'),
    sourceKind: choice(row, 'sourceKind', ['own_hit', 'external_hit', 'manual_seed']),
    sourceRef: str(row, 'sourceRef'),
    title: str(row, 'title'),
    rules: rules(obj(row, 'rules')),
    data: { asOf: text(data, 'asOf') },
    pick: nullableObject(row, 'pick', pick),
    detail: obj(row, 'detail'),
    history: list(row, 'history', item => ({
      ...weekLabel(item),
      pickRef: str(item, 'pickRef'),
      status: choice(item, 'status', statuses),
      reads: count(item, 'reads'),
      corrections: list(item, 'corrections', event => ({
        decisionRef: str(event, 'decisionRef'),
        kind: choice(event, 'kind', ['marked_wrong', 'recorded_wrong']),
        reason: reason(event, 'reason'),
        at: str(event, 'at'),
        undone: bool(event, 'undone'),
      })),
    })),
  };
}
