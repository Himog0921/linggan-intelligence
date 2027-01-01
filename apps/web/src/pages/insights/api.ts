import { ApiError, isRecord, requestJson } from '../../shared/api';
import { bool, decode, field, list, obj, optBool, optNum, optObj, optStr, ShapeError, str, strList, type Json } from '../../shared/decode';

const root = '/api/insights';
const notes = root + '/discovery/notes';
const segment = encodeURIComponent;
const domain = (item: Json) => ({ ref: str(item, 'domain_ref'), name: str(item, 'name'), tier: optStr(item, 'external_tier'), role: optStr(item, 'role') });

export async function domains(signal: AbortSignal) {
  return decode(await requestJson(root + '/domains', { signal }), row => ({
    domains: list(row, 'domains', domain), selected: optStr(row, 'selected_domain'), admin: bool(row, 'admin'),
  }));
}

// Keep wire counts exact through rendering, including integers outside Number's safe range.
function count(row: Json, name: string) {
  const value = row[name];
  if (value == null) return null;
  if (typeof value === 'string' && /^\d+$/.test(value)) return value;
  if (typeof value === 'number' && Number.isSafeInteger(value) && value >= 0) return String(value);
  throw new ShapeError(name);
}
function parseWorkSummary(row: Json) {
  const work = obj(row, 'work_ref');
  const evaluation = optObj(row, 'evaluation');
  const preview = obj(row, 'study_preview');
  const check = optObj(row, 'comment_check');
  const personal = optObj(row, 'my_state');
  const metrics = optObj(row, 'metrics');
  const metric = (key: string) => {
    const source = metrics && optObj(metrics, key);
    return source && { state: str(source, 'state'), observedAt: optStr(source, 'observed_at'),
      sourceRef: optStr(source, 'source_ref'), channel: optStr(source, 'channel') };
  };
  const measure = (key: string) => {
    const source = metrics && optObj(metrics, key);
    return source && { ...metric(key), value: count(source, 'value') };
  };
  const ctr = metrics && optObj(metrics, 'cover_ctr_bps');
  return {
    state: str(row, 'state'), profile: optStr(work, 'profile_ref'), evaluationRef: optStr(work, 'evaluation_ref'),
    originDomain: optStr(work, 'origin_domain_ref'), identity: str(work, 'identity_state'), allowedUse: str(work, 'allowed_use'),
    evaluation: evaluation && {
      rule: str(evaluation, 'rule_revision_ref'), evaluatedAt: str(evaluation, 'evaluated_at'),
      reasons: strList(evaluation, 'reason_codes'), featured: bool(evaluation, 'featured'),
      tier: optStr(evaluation, 'external_tier'), performance: optStr(evaluation, 'own_perf_tier'),
      coverTier: optStr(evaluation, 'cover_ctr_tier'), maturity: optStr(evaluation, 'maturity_state'),
      diagnosis: optStr(evaluation, 'diagnosis'), early: optBool(evaluation, 'early_qualified'),
    },
    metrics: metrics && {
      likes: measure('like_count'), saves: measure('collect_count'), comments: measure('comment_count'),
      views: measure('view_count'), ctr: ctr && { ...metric('cover_ctr_bps'), value: optNum(ctr, 'value') },
    },
    commentCheck: check && {
      state: str(check, 'state'), platform: count(check, 'platform_count'), sampled: count(check, 'sampled_count'),
      excluded: count(check, 'excluded_count'), matched: count(check, 'matched_count'), ratio: optNum(check, 'ratio_bps'),
      sampledAt: optStr(check, 'sample_as_of'), verifiedEffective: count(check, 'verified_effective_count'),
      verifiedRevision: optStr(check, 'verified_effective_revision_ref'),
    },
    studyPreview: {
      state: str(preview, 'state'), kind: optStr(preview, 'kind'), shortAction: optStr(preview, 'short_action'),
      fragment: optStr(preview, 'fragment_ref'), revision: optStr(preview, 'revision_ref'),
      proofCount: optNum(preview, 'proof_count'), origin: optStr(preview, 'origin_kind'), method: optStr(preview, 'method_ref'),
    },
    myState: personal && { bookmarked: bool(personal, 'bookmarked'), currentPlan: optStr(personal, 'current_plan_ref'),
      pinnedEvaluation: optStr(personal, 'pinned_evaluation_ref') },
  };
}

type Snapshot = ReturnType<typeof parseWorkSummary>;
export type WorkSummary = Snapshot & { pinned?: Snapshot | null };
export type WorkSummarySubject = { key: string; subject_ref: string } & (
  { source_kind: 'discovery' | 'corpus' | 'publication' | 'topic_source' } |
  { source_kind: 'plan_material'; plan_ref: string }
);

export async function workSummaries(domain: string, subjects: readonly WorkSummarySubject[], signal: AbortSignal) {
  return decode(await requestJson(root + '/work-summaries', {
    method: 'POST', body: { domain_ref: domain, subjects }, signal,
  }), row => {
    if (str(row, 'domain_ref') !== domain) throw new ShapeError('domain_ref');
    return new Map(Object.entries(obj(row, 'items')).map(([key, value]) => {
      if (!isRecord(value)) throw new ShapeError('items');
      const saved = optObj(value, 'pinned_summary');
      return [key, { ...parseWorkSummary(value), pinned: saved && parseWorkSummary(saved) }];
    }));
  });
}

function strings(row: Json, name: string) {
  if (!Array.isArray(field(row, name))) throw new ShapeError(name);
  return strList(row, name);
}
function plan(row: Json) {
  return {
    status: str(row, 'status'), target: count(row, 'target_new_count'), collected: count(row, 'first_collected_count'),
    next: optStr(row, 'next_attempt_at'), stop: optStr(row, 'stop_reason'),
  };
}
function parseNote(row: Json) {
  const source = str(row, 'source_kind');
  if (source !== 'external_material' && source !== 'own_publication') throw new ShapeError('source_kind');
  const intent = optObj(row, 'plan');
  const work = optObj(row, 'work_summary');
  return {
    ref: str(row, 'profile_ref'), evaluation: str(row, 'evaluation_ref'), domain: str(row, 'domain_ref'),
    domainName: optStr(row, 'domain_name'), domains: list(row, 'domains', domain), own: source === 'own_publication',
    title: optStr(row, 'title'), cover: optStr(row, 'cover'), published: optStr(row, 'published_at'),
    firstSeen: optStr(row, 'first_seen_at'), firstQualified: optStr(row, 'first_qualified_observed_at'),
    changed: optStr(row, 'last_material_change_at'), event: optStr(row, 'event_kind'), eventTime: optStr(row, 'event_at'), publishedDay: optStr(row, 'published_business_date'),
    likes: count(row, 'like_count'), saves: count(row, 'collect_count'), comments: count(row, 'comment_count'),
    views: count(row, 'view_count'), ctr: optNum(row, 'cover_ctr_bps'),
    tier: optStr(row, 'external_tier'), performance: optStr(row, 'own_perf_tier'), coverTier: optStr(row, 'cover_ctr_tier'),
    diagnosis: optStr(row, 'diagnosis'), maturity: optStr(row, 'maturity_state'), days: optNum(row, 'days_remaining'),
    early: optBool(row, 'early_qualified'), due: optStr(row, 'due_date'), viewsAt: optStr(row, 'views_as_of'), ctrAt: optStr(row, 'ctr_as_of'),
    sample: count(row, 'sampled_comment_count'), matched: count(row, 'hook_matched_count'), ratio: optNum(row, 'hook_ratio_bps'),
    automatic: optBool(row, 'channel_a_auto'),
    sampledAt: optStr(row, 'sample_as_of'), hook: optStr(row, 'hook_check_state'),
    reasons: strList(row, 'reason_codes'), a: optBool(row, 'channel_a_eligible'), b: optBool(row, 'channel_b_eligible'),
    plan: intent && plan(intent), bookmarked: bool(row, 'bookmarked'), actions: strings(row, 'allowed_actions'),
    request: optStr(row, 'request_ref'), publication: optStr(row, 'publication_url'),
    workSummary: work && parseWorkSummary(work),
  };
}
export type Note = ReturnType<typeof parseNote> & { titleUse?:'expression_only'|'content' };

// Title lookup returns only authorized peer metadata. Read the complete work
// and its current usage permissions separately when opening an original.
export async function readTitleExamples(domain: string, terms: string[], profiles: string[], signal: AbortSignal) {
  const params = new URLSearchParams({domain_ref:domain});
  const words = terms.filter(t => t && !t.includes(',') && Array.from(t).length <= 24).slice(0,16);
  if (words.length) params.set('q',words.join(','));
  if (profiles.length) params.set('profiles',profiles.slice(0,16).join(','));
  return decode(await requestJson(root + '/discovery/title-examples?' + params, {signal}), row => {
    if (str(row,'domain_ref') !== domain) throw new ShapeError('domain_ref');
    return list(row,'items', item => {
      const use = str(item,'allowed_use');
      if (use !== 'content' && use !== 'expression_only') return null;
      const note:Note = {...parseNote(item),titleUse:use};
      return note.domain === domain && !note.own ? note : null;
    }).filter((n):n is Note => n !== null);
  });
}

export async function page(query: string, cursor: string | null, signal: AbortSignal) {
  const params = new URLSearchParams(query);
  if (cursor) params.set('cursor', cursor);
  return decode(await requestJson(notes + '?' + params, { signal }), row => {
    const more = bool(row, 'has_more');
    const next = optStr(row, 'next_cursor');
    if (more && !next) throw new ShapeError('next_cursor');
    return {
      notes: list(row, 'items', parseNote), next: more ? next : null, asOf: optStr(row, 'as_of'),
      building: bool(row, 'building'), progress: optStr(row, 'progress'),
    };
  });
}
export async function detail(ref: string, evaluation: string | undefined, signal: AbortSignal, domain?: string) {
  const params = new URLSearchParams();
  if (evaluation) params.set('evaluation_ref', evaluation);
  if (domain) params.set('domain_ref', domain);
  const suffix = params.size ? '?' + params.toString() : '';
  return decode(await requestJson(notes + '/' + segment(ref) + suffix, { signal }), row => {
    const metrics = optObj(row, 'metrics');
    const metric = (name: string) => {
      const m = metrics && optObj(metrics, name);
      return m && { value: count(m, 'value'), state: optStr(m, 'state'), channel: optStr(m, 'channel'),
        observed: optStr(m, 'observed_at'), created: optStr(m, 'created_at'), source: optStr(m, 'source_ref') };
    };
    return {
      ...parseNote(row), body: optStr(row, 'body'), images: strList(row, 'images'), url: optStr(row, 'original_url'),
      author: optStr(row, 'author_name'), authorKnown: optBool(row, 'author_known'), excluded: count(row, 'excluded_comments'),
      viewState: optStr(row, 'view_state'), ctrState: optStr(row, 'ctr_state'), previous: optStr(row, 'previous_tier'), rule: optStr(row, 'rule_version'),
      latest: optStr(row, 'latest_observed_at'), previousCover: optStr(row, 'previous_cover_ctr_tier'),
      metrics: { 赞: metric('like_count'), 藏: metric('collect_count'), 平台评: metric('comment_count') },
    };
  });
}
export type Detail = Awaited<ReturnType<typeof detail>>;

function distribution(row: Json, key: string) {
  const values = obj(row, key);
  return Object.fromEntries(Object.keys(values).map(k => [k, count(values, k)]));
}
export async function summary(query: string, signal: AbortSignal) {
  return decode(await requestJson(root + '/semantic/summary?' + query, { signal }), row => {
    const admin = optObj(row, 'admin');
    const run = admin && optObj(admin, 'latest_run');
    return {
      asOf: optStr(row, 'as_of'), total: count(row, 'total'), external: count(row, 'external_count'), own: count(row, 'own_count'),
      external_tier: distribution(row, 'external_tier'), own_perf_tier: distribution(row, 'own_perf_tier'),
      cover_ctr_tier: distribution(row, 'cover_ctr_tier'), known: count(row, 'comment_known'), high: count(row, 'high_comments'),
      highSampled: count(row, 'high_sampled'), checked: count(row, 'checked'), unchecked: count(row, 'unchecked'), a: count(row, 'channel_a'), b: count(row, 'channel_b'),
      mature: count(row, 'mature'), reads: count(row, 'read_filled'), clicks: count(row, 'ctr_filled'), both: count(row, 'both_filled'),
      dates: count(row, 'date_pending'), engagement: count(row, 'engagement_pending'), plans: count(row, 'plan_count'),
      admin: admin && {
        overdue: optObj(admin, 'overdue_by_reason') ? distribution(admin, 'overdue_by_reason') : null,
        incremental: optStr(admin, 'last_incremental'), pending: count(admin, 'pending'), failed: count(admin, 'failed'), oldest: optStr(admin, 'oldest_due'),
        run: run && { ref: str(run, 'run_ref'), stage: str(run, 'stage'), processed: count(run, 'processed'),
          mode: optStr(run, 'mode'), failure: optStr(run, 'error_code'), cutoff: optStr(run, 'cutoff'),
          reused: count(run, 'reused'), excluded: count(run, 'excluded'), total: count(run, 'total'), failed: count(run, 'failed'), finished: optStr(run, 'finished_at') },
      },
    };
  });
}
export async function plans(domain: string, status: string, due: boolean, signal: AbortSignal) {
  const params = new URLSearchParams({ domain_ref: domain });
  if (status) params.set('status', status);
  if (due) params.set('due', 'true');
  return decode(await requestJson(root + '/comment-plans?' + params, { signal }), row =>
    list(row, 'items', item => ({
      ...plan(item), title: optStr(item, 'title'), trigger: optStr(item, 'trigger_kind'), ref: str(item, 'plan_ref'), work: str(item, 'content_public_ref'), due: optStr(item, 'due_at'),
      execution: optStr(item, 'execution_domain_ref'), blocked: optStr(item, 'blocked_reason'), run: optStr(item, 'collection_run_ref'),
      attempts: list(item, 'attempts', attempt => ({
        receipts: strList(attempt, 'receipt_refs'), submitted: count(attempt, 'submitted_count'),
        collected: count(attempt, 'first_collected_count'), published: count(attempt, 'newly_published_count'), unknown: count(attempt, 'unknown_time_count'),
        before: count(attempt, 'sample_before'), after: count(attempt, 'sample_after'), accepted: count(attempt, 'accepted_count'),
        duplicates: count(attempt, 'duplicate_count'), stop: optStr(attempt, 'stop_reason'),
        start: optStr(attempt, 'started_at'), end: optStr(attempt, 'ended_at'),
      })),
    })));
}
export async function retryPlan(ref: string) {
  return decode(await requestJson(root + '/comment-plans/' + segment(ref) + '/retry', { method: 'POST' }), row => {
    if (str(row, 'plan_ref') !== ref || str(row, 'status') !== 'scheduled') throw new ShapeError('plan_ref');
    return optStr(row, 'next_attempt_at');
  });
}
export async function bookmark(ref: string, desired: boolean) {
  return decode(await requestJson(notes + '/' + segment(ref) + '/bookmark', { method: desired ? 'PUT' : 'DELETE' }),
    row => bool(row, 'bookmarked'));
}
export async function research(note: Note) {
  if (note.request) {
    return decode(await requestJson(root + '/research-requests/' + segment(note.request), { method: 'DELETE' }),
      row => {
        if (str(row, 'status') !== 'cancelled') throw new ShapeError('status');
        return null;
      });
  }
  return decode(await requestJson(notes + '/' + segment(note.ref) + '/request-research', {
    method: 'POST', body: { evaluation_ref: note.evaluation },
  }), row => str(row, 'request_ref'));
}
export function status(error: unknown) {
  return error instanceof ApiError && error.failure.kind === 'http' ? error.failure.status : null;
}
export function revoked(error: unknown) {
  return [401, 403, 404].some(code => status(error) === code);
}
export function failure(error: unknown) {
  if (status(error) === 401) return '会话已过期，请重新登录。';
  if (revoked(error)) return '当前内容已不可见，请重新选择范围。';
  if (status(error) === 409) return '内容已更新，请刷新并确认最新版本。';
  if (error instanceof ApiError && isRecord(error.responseBody) && typeof error.responseBody.message === 'string') {
    return error.responseBody.message;
  }
  if (error instanceof ApiError && error.failure.kind === 'invalid_response') return '无法核对返回内容，请刷新重试。';
  return '暂时无法确认结果，请检查网络后重试。';
}
