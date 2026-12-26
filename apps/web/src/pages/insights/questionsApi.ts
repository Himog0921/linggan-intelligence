import { requestJson } from '../../shared/api';
import { bool, decode, list, optStr, ShapeError, str, type Json } from '../../shared/decode';
import { choice, reference } from './topicsApi';

const root = '/api/insights/';
const roles = ['support', 'counter', 'limit', 'context'] as const;
const actions = ['keep', 'amend', 'pending', 'withdraw'] as const;
export type ObservationRole = typeof roles[number];
export type Ruling = typeof actions[number];

function observation(row: Json) {
  return {
    ref: reference(row, 'evidence_ref'), profile: reference(row, 'profile_ref'), topic: reference(row, 'topic_ref'),
    role: choice(row, 'role', roles), quote: str(row, 'quote'),
  };
}

export async function readCoverage(question: string, domain: string, signal: AbortSignal) {
  const value = await requestJson(root + 'questions/' + encodeURIComponent(question) + '/coverage', { signal });
  return decode(value, row => {
    if (reference(row, 'question_ref') !== question || reference(row, 'domain_ref') !== domain) {
      throw new ShapeError('question identity');
    }
    return {
      ref: question, revision: str(row, 'revision'), question: str(row, 'question'), claim: str(row, 'claim'),
      conditions: str(row, 'conditions'), sample: str(row, 'sample_range'), alternative: str(row, 'alternative'),
      discriminator: str(row, 'discriminator'), next: str(row, 'next_check'), asOf: str(row, 'as_of'),
      canDecide: bool(row, 'can_decide'), suggestion: str(row, 'suggestion'),
      state: choice(row, 'state', ['proposed', 'confirmed', 'withdrawn', 'needs_review']),
      observations: list(row, 'observations', observation), candidates: list(row, 'candidates', observation),
      topics: list(row, 'topics', item => ({ ref: reference(item, 'topic_ref'), decision: str(item, 'decision') })),
      history: list(row, 'history', item => ({
        action: choice(item, 'action', actions), reason: str(item, 'reason'), at: str(item, 'recorded_at'),
        claim: optStr(item, 'claim'),
      })),
    };
  });
}
export type Coverage = Awaited<ReturnType<typeof readCoverage>>;
export type Change = {
  kind: 'observations'; topic_ref: string; evidence_ref: string; role: ObservationRole;
} | { kind: 'decisions'; action: Ruling; claim?: string; reason: string };

export async function propose(topic: string, body: Record<string, string>) {
  return decode(await requestJson(root + 'topics/' + encodeURIComponent(topic) + '/questions',
    { method: 'POST', body }), row => reference(row, 'question_ref'));
}

export async function changeQuestion(question: Coverage, change: Change) {
  const { kind, ...payload } = change;
  const value = await requestJson(root + 'questions/' + encodeURIComponent(question.ref) + '/' + kind,
    { method: 'POST', body: { ...payload, revision: question.revision } });
  return decode(value, row => {
    if (reference(row, 'question_ref') !== question.ref || str(row, 'revision') === question.revision
      || (change.kind === 'decisions' && str(row, 'action') !== change.action)) throw new ShapeError('review receipt');
    return str(row, 'revision');
  });
}
