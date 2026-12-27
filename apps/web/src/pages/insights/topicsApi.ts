import { requestJson } from '../../shared/api';
import { bool, decode, field, list, optNum, optObj, optStr, ShapeError, str, strList, type Json } from '../../shared/decode';

const root = '/api/insights/topics';
const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export function reference(row: Json, key: string) {
  const value = str(row, key);
  if (!uuid.test(value)) throw new ShapeError(key);
  return value;
}

export function optionalReference(row: Json, key: string) {
  return row[key] == null ? null : reference(row, key);
}

export function choice<T extends string>(row: Json, key: string, options: readonly T[]) {
  const value = str(row, key);
  const result = options.find(option => option === value);
  if (!result) throw new ShapeError(key);
  return result;
}

export function count(row: Json, key: string) {
  const value = optNum(row, key);
  if (value !== null && (!Number.isSafeInteger(value) || value < 0)) throw new ShapeError(key);
  return value;
}

function summary(row: Json) {
  return {
    ref: reference(row, 'topic_ref'), domain: reference(row, 'domain_ref'),
    revision: str(row, 'revision'), reader: str(row, 'reader'), scene: str(row, 'scene'),
    decision: str(row, 'decision'), scope: str(row, 'answer_scope'),
    status: choice(row, 'status', ['candidate', 'formal', 'archived']),
    onHold: row.on_hold == null ? null : bool(row, 'on_hold'),
    leadSource: row.lead_source == null ? null : choice(row, 'lead_source', ['reader', 'original']),
    bookmarked: bool(row, 'bookmarked'),
  };
}
export type TopicSummary = ReturnType<typeof summary>;

export function topicCanStart(topic: TopicSummary) {
  return topic.status !== 'archived' && topic.onHold !== true;
}

export function topicEvidence(row: Json) {
  const text = optObj(row, 'text_location');
  const image = optObj(row, 'image_location');
  const context = optObj(row, 'context');
  return {
    ...(row.material_ref == null ? {} : { materialRef: reference(row, 'material_ref'), materialRevision: optionalReference(row, 'material_revision_ref') }),
    ref: reference(row, 'evidence_ref'), profile: optionalReference(row, 'profile_ref'),
    quote: optStr(row, 'quote'), role: choice(row, 'role', ['support', 'counter', 'limit', 'context', 'expression']),
    sourceVersion: optStr(row, 'source_version'), observedAt: optStr(row, 'observed_at'),
    occurredAt: optStr(row, 'occurred_at'),
    text: text && { before: optStr(text, 'before'), quote: str(text, 'quote'), after: optStr(text, 'after') },
    image: image && { ref: reference(image, 'materialization_ref'), position: count(image, 'position') },
    context: context && {
      state: optStr(context, 'state'), speaker: optStr(context, 'speaker_relation'), event: optStr(context, 'event_relation'),
      parentQuote: optStr(context, 'parent_quote'),
    },
  };
}
export type TopicEvidence = ReturnType<typeof topicEvidence>;

function pathCounts(path: Json) {
  return {
    qualified: bool(path, 'qualified'), gaps: strList(path, 'gaps'),
    works: count(path, 'works'), authors: count(path, 'authors'), statements: count(path, 'statements'),
    people: count(path, 'people'), verifiedComments: count(path, 'verified_comments'),
    evidenceRefs: strList(path, 'evidence_refs'),
  };
}

function topicDetail(row: Json) {
  return {
    ...summary(row),
    angles: list(row, 'angles', angle => ({
      ref: reference(angle, 'task_ref'), revision: reference(angle, 'revision_ref'),
      profile: optionalReference(angle, 'profile_ref'), decision: str(angle, 'decision'),
      disposition: choice(angle, 'disposition', ['attach', 'add_angle', 'propose', 'hold']),
      reason: optStr(angle, 'reason'), nextCheck: optStr(angle, 'next_check'),
      editorialUse: optStr(angle, 'editorial_use'), action: optStr(angle, 'next_action'),
      limits: angle.limits == null ? null : strList(angle, 'limits'), recordedAt: optStr(angle, 'recorded_at'),
    })),
    evidence: list(row, 'evidence', topicEvidence),
    paths: list(row, 'paths', path => ({
      ...pathCounts(path),
      kind: choice(path, 'kind', ['multi', 'discussion']),
      samples: path.works_detail === undefined ? [] : list(path, 'works_detail', item => ({
        ...pathCounts(item), profile: strList(item, 'profile_refs')[0] ?? null,
      })),
    })),
    changes: row.changes === undefined ? [] : list(row, 'changes', change => ({
      task: reference(change, 'task_ref'), before: optStr(change, 'before'), after: optStr(change, 'after'),
      reason: str(change, 'reason'), kept: bool(change, 'kept'), gap: optStr(change, 'gap'),
      actions: strList(change, 'allowed_actions'),
    })),
    themes: row.themes === undefined ? [] : list(row, 'themes', theme => ({
      ref: reference(theme, 'theme_ref'), name: str(theme, 'name'),
    })),
    feedback: row.feedback === undefined ? null : list(row, 'feedback', item => ({
      kind: choice(item, 'kind', ['misassigned', 'mixed_people', 'not_transferable']),
      reason: str(item, 'reason'), at: optStr(item, 'recorded_at'),
    })),
    questions: row.questions === undefined ? [] : list(row, 'questions', question => ({
      ref: reference(question, 'question_ref'), question: str(question, 'question'),
    })),
  };
}
export type TopicDetail = ReturnType<typeof topicDetail>;
export type TopicScope = { domain: string; profile?: string | null };

export async function readTopics(scope: TopicScope, bookmarked: boolean, cursor: string | null, signal: AbortSignal) {
  const params = new URLSearchParams({ domain_ref: scope.domain, limit: '6' });
  if (scope.profile) params.set('profile_ref', scope.profile);
  if (bookmarked) params.set('bookmarked', 'true');
  if (cursor) params.set('cursor', cursor);
  return decode(await requestJson(root + '?' + params, { signal }), row => {
    field(row, 'next_cursor');
    const next = optStr(row, 'next_cursor');
    const items = list(row, 'items', summary);
    if (next !== null && (!next.trim() || next === cursor)) throw new ShapeError('next_cursor');
    if (items.some(item => item.domain !== scope.domain)) throw new ShapeError('domain_ref');
    return { items, next };
  });
}

function topicUrl(ref: string) {
  return root + '/' + encodeURIComponent(ref);
}

export async function readTopic(ref: string, domain: string, signal: AbortSignal, evidence = false) {
  return decode(await requestJson(topicUrl(ref) + (evidence ? '/evidence' : ''), { signal }), row => {
    const detail = topicDetail(row);
    if (detail.ref !== ref || detail.domain !== domain) throw new ShapeError('topic identity');
    return detail;
  });
}

export async function bookmarkTopic(topic: TopicSummary) {
  const expected = !topic.bookmarked;
  const params = new URLSearchParams({ revision: topic.revision });
  return decode(await requestJson(topicUrl(topic.ref) + '/bookmark?' + params, {
    method: expected ? 'PUT' : 'DELETE',
  }), row => {
    if (reference(row, 'topic_ref') !== topic.ref || bool(row, 'bookmarked') !== expected) {
      throw new ShapeError('bookmark receipt');
    }
    return expected;
  });
}

export const feedbackKinds = [
  { value: 'misassigned', label: '归错选题' },
  { value: 'mixed_people', label: '混淆了人物' },
  { value: 'not_transferable', label: '做法无法迁移' },
] as const;
export type FeedbackKind = typeof feedbackKinds[number]['value'];

export async function sendTopicFeedback(topic: TopicSummary, kind: FeedbackKind, reason: string) {
  return decode(await requestJson(topicUrl(topic.ref) + '/feedback', {
    method: 'POST', body: { revision: topic.revision, kind, reason },
  }), row => reference(row, 'feedback_ref'));
}
