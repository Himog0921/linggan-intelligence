import { isRecord, requestJson } from '../../shared/api';
import { bool, decode, field, list, num, optObj, optStr, ShapeError, str, strList, type Json } from '../../shared/decode';

const notes = '/api/insights/discovery/notes';
const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
export const slots = ['conclusion', 'construction', 'readers', 'expression'] as const;
const states = ['not_run', 'queued', 'running', 'waiting', 'ready', 'partial', 'no_signal', 'failed', 'stale', 'unavailable'] as const;
const countLabels = {
  platform_total: '平台总评', collected: '已采发言', admitted: '获准研究', reviewed: '已审发言',
  effective: '有效发言', distinct_readers: '可辨读者',
} as const;
export const countKeys = Object.keys(countLabels) as (keyof typeof countLabels)[];
export { countLabels };

function choice<T extends string>(row: Json, name: string, values: readonly T[]): T {
  const value = values.find(item => item === str(row, name));
  if (!value) throw new ShapeError(name);
  return value;
}
function id(row: Json, name: string) {
  const value = str(row, name);
  if (!uuid.test(value)) throw new ShapeError(name);
  return value;
}
function version(row: Json, name: string) {
  const value = str(row, name);
  if (!value.trim()) throw new ShapeError(name);
  return value;
}
function date(row: Json, name: string) {
  const value = optStr(row, name);
  if (value !== null && (!/^\d{4}-\d{2}-\d{2}T.*(?:Z|[+-]\d{2}:\d{2})$/i.test(value) || !Number.isFinite(Date.parse(value)))) {
    throw new ShapeError(name);
  }
  return value;
}
function strings(row: Json, name: string) {
  if (!Array.isArray(field(row, name))) throw new ShapeError(name);
  return strList(row, name);
}
function evidenceRefs(row: Json) {
  const values = strings(row, 'evidence_refs');
  if (values.some(value => !uuid.test(value))) throw new ShapeError('evidence_refs');
  return values;
}
function optionalList<T>(row: Json, name: string, parse: (item: Json) => T) {
  return field(row, name) === null ? null : list(row, name, parse);
}
function natural(row: Json, name: string) {
  const value = num(row, name);
  if (value < 0 || !Number.isSafeInteger(value)) throw new ShapeError(name);
  return value;
}
function decimal(row: Json, name: string) {
  const value = field(row, name);
  if (value === null || (typeof value === 'string' && /^\d+$/.test(value))) return value;
  throw new ShapeError(name);
}

export type ResearchSlot = typeof slots[number];
export type ResearchState = typeof states[number] | 'unverified';

function fragment(row: Json) {
  const asset = optObj(row, 'expression_asset');
  return {
    key: str(row, 'fragment_key'), kind: str(row, 'claim_kind'), text: str(row, 'text'),
    refs: evidenceRefs(row), use: str(row, 'use_label'),
    asset: asset && {
      kind: str(asset, 'asset_kind'), observation: str(asset, 'observation'), origin: optStr(asset, 'origin_kind'),
      operation: optStr(asset, 'operation'), steps: strings(asset, 'steps'), preserve: optStr(asset, 'preserve'),
      replace: optStr(asset, 'replace'), avoidWhen: optStr(asset, 'avoid_when'), useWhen: optStr(asset, 'when_to_use'),
      slots: strings(asset, 'slot_candidates'), limits: strings(asset, 'limitations'),
    },
  };
}

export type ResearchFragment = ReturnType<typeof fragment>;

function block(value: unknown, slot: ResearchSlot) {
  const fallback = { slot, state: 'unverified' as ResearchState, revision: null, reason: null, updatedAt: null,
    fragments: null, gaps: null };
  try {
    if (!isRecord(value)) throw new ShapeError('blocks');
    const state: ResearchState = choice(value, 'state', states);
    return {
      slot, state, revision: optStr(value, 'revision_ref'), reason: optStr(value, 'reason_code'),
      updatedAt: date(value, 'updated_at'), fragments: list(value, 'fragments', fragment), gaps: strings(value, 'gap_codes'),
    };
  } catch (error) {
    if (error instanceof ShapeError) return fallback;
    throw error;
  }
}

export type ResearchBlock = ReturnType<typeof block>;

function task(row: Json) {
  const origin = choice(row, 'origin', ['original', 'independent']);
  const disposition = choice(row, 'disposition', ['attach', 'add_angle', 'propose', 'hold']);
  const proposal = optObj(row, 'proposal');
  return {
    ref: id(row, 'task_ref'), revision: version(row, 'revision_ref'), origin, disposition,
    decision: str(row, 'decision'), scope: str(row, 'answer_scope'), reason: str(row, 'reason'),
    nextCheck: optStr(row, 'next_check'), refs: evidenceRefs(row),
    proposal: proposal && disposition !== 'hold' ? {
      title: optStr(proposal, 'title'), points: strings(proposal, 'points'), fragmentKeys: strings(proposal, 'fragment_keys'),
    } : null,
  };
}
export type ResearchTask = ReturnType<typeof task>;

function coverage(row: Json) {
  return { counts: Object.fromEntries(countKeys.map(key => [key, decimal(row, key)])),
    asOf: date(row, 'as_of'), scope: optStr(row, 'scope'), gaps: strings(row, 'gap_codes') };
}
function change(row: Json) {
  return {
    ref: id(row, 'change_ref'), taskRef: optStr(row, 'task_ref'),
    fragmentKeys: strings(row, 'affected_fragment_keys'), kind: str(row, 'kind'),
    before: optStr(row, 'before'), after: optStr(row, 'after'), why: str(row, 'why'),
    kept: strings(row, 'kept'), gaps: strings(row, 'gaps'), actions: strings(row, 'allowed_actions'),
  };
}

const executionStates = ['idle', 'waiting', 'queued', 'running', 'failed', 'settled', 'unknown'] as const;

function progress(root: Json) {
  // Additive progress has its own boundary. An older or unrecognized summary
  // leaves its state unknown and does not suppress evidence-backed results.
  try {
    const row = optObj(root, 'progress');
    if (!row) return null;
    const request = optObj(row, 'my_request');
    return {
      myRequest: request && {
        ref: id(request, 'request_ref'), status: choice(request, 'status', ['pending', 'fulfilled', 'cancelled', 'blocked']),
        createdAt: date(request, 'created_at'), endedAt: date(request, 'ended_at'), reason: optStr(request, 'reason_code'),
      },
      components: row.components == null ? null : list(row, 'components', item => ({
        slot: choice(item, 'slot', slots), required: bool(item, 'required'), availability: choice(item, 'availability', states),
        execution: choice(item, 'execution', executionStates), reason: optStr(item, 'reason_code'), updatedAt: date(item, 'updated_at'),
      })),
      remaining: row.remaining == null ? null : list(row, 'remaining', item => ({
        slot: choice(item, 'slot', slots), reason: optStr(item, 'reason_code'),
      })),
      revision: optStr(row, 'progress_revision'),
    };
  } catch (error) {
    if (error instanceof ShapeError) return null;
    throw error;
  }
}
export type ResearchProgress = NonNullable<ReturnType<typeof progress>>;

export function decodeResearchBrief(value: unknown, profile: string, evaluation: string, domain: string) {
  return decode(value, row => {
    if (str(row, 'schema_version') !== 'insights.research.v1' || id(row, 'profile_ref') !== profile ||
        id(row, 'evaluation_ref') !== evaluation || id(row, 'domain_ref') !== domain) {
      throw new ShapeError('research identity');
    }
    const availability = choice(row, 'availability', ['disabled', 'enabled']);
    const updatedAt = date(row, 'updated_at');
    const revision = optStr(row, 'brief_revision');
    const purpose = row.purpose === null ? null : choice(row, 'purpose', ['operating', 'expression']);
    const rawBlocks = field(row, 'blocks');
    const actions = strings(row, 'allowed_actions');
    if (availability === 'disabled') {
      if (rawBlocks !== null) throw new ShapeError('blocks');
      return { availability, purpose, updatedAt, revision: null, actions, blocks: null, originalTask: null,
        independentTasks: null, taskCoverage: 'unknown' as const, coverage: null, changes: null, nomination: null, progress: null };
    }
    if (!Array.isArray(rawBlocks)) throw new ShapeError('blocks');
    const blocks = slots.map(slot => {
      const matching = rawBlocks.filter(item => isRecord(item) && item.slot === slot);
      return block(matching.length === 1 ? matching[0] : null, slot);
    });
    const original = optObj(row, 'original_task');
    const originalTask = original && task(original);
    const independentTasks = optionalList(row, 'independent_tasks', task);
    if ((originalTask && originalTask.origin !== 'original') ||
        independentTasks?.some(item => item.origin !== 'independent' || item.ref === originalTask?.ref)) {
      throw new ShapeError('task origin');
    }
    const counts = optObj(row, 'coverage');
    const rawNomination = optObj(row, 'nomination');
    const nomination = rawNomination && { ref: id(rawNomination, 'request_ref'), status: choice(rawNomination, 'status', ['pending']) };
    return {
      availability, purpose, updatedAt, revision, actions, blocks, originalTask, independentTasks,
      taskCoverage: choice(row, 'task_coverage', ['unknown', 'partial', 'complete']),
      coverage: counts && coverage(counts), changes: optionalList(row, 'changes', change), nomination, progress: progress(row),
    };
  });
}
export type ResearchBrief = ReturnType<typeof decodeResearchBrief>;

export function decodeResearchEvidence(value: unknown, profile: string, revision: string, evidence: string) {
  return decode(value, row => {
    if (id(row, 'profile_ref') !== profile || str(row, 'brief_revision') !== revision || id(row, 'evidence_ref') !== evidence) {
      throw new ShapeError('evidence identity');
    }
    const kind = choice(row, 'kind', ['title', 'body', 'comment', 'image', 'transcript']);
    const sourceProfile = optStr(row, 'source_profile_ref');
    if (sourceProfile !== null && !uuid.test(sourceProfile)) throw new ShapeError('source_profile_ref');
    const text = optObj(row, 'text_location');
    const image = optObj(row, 'image_location');
    const context = optObj(row, 'context');
    if (kind === 'image' ? !image || !!text || !sourceProfile : !text || !!image) throw new ShapeError('evidence location');
    const location = text && {
      field: str(text, 'field'), start: natural(text, 'start'), end: natural(text, 'end'), before: optStr(text, 'before'),
      quote: version(text, 'quote'), after: optStr(text, 'after'),
    };
    if (location && (location.end <= location.start || location.field !== kind)) throw new ShapeError('text_location');
    const transcript = kind === 'transcript' && text && location ? {
      blockPosition: natural(text, 'block_position'),
      startMs: text.time_start_ms === null ? null : natural(text, 'time_start_ms'),
      endMs: text.time_end_ms === null ? null : natural(text, 'time_end_ms'),
    } : null;
    if (transcript && (
      transcript.blockPosition === 0 ||
      (transcript.startMs === null) !== (transcript.endMs === null) ||
      (transcript.startMs !== null && transcript.endMs !== null && transcript.endMs < transcript.startMs)
    )) throw new ShapeError('transcript location');
    return {
      kind, sourceProfile, sourceVersion: version(row, 'source_version'),
      observedAt: date(row, 'observed_at'), occurredAt: date(row, 'occurred_at'), text: location, transcript,
      image: image && {
        ref: id(image, 'materialization_ref'),
        position: field(image, 'position') === null ? null : natural(image, 'position'),
        purpose: optStr(image, 'purpose'),
      },
      context: context && {
        state: choice(context, 'state', ['root', 'direct', 'thread_only', 'waiting', 'unknown']),
        speaker: choice(context, 'speaker_relation', ['same', 'different', 'unknown']),
        event: choice(context, 'event_relation', ['same', 'distinct', 'unknown']),
      },
      contribution: list(row, 'contribution', item => ({
        key: str(item, 'fragment_key'), role: choice(item, 'role', ['support', 'limit', 'counter', 'context', 'expression']),
        use: str(item, 'use_label'),
      })),
    };
  });
}
export type Evidence = ReturnType<typeof decodeResearchEvidence>;

export async function readResearchBrief(profile: string, evaluation: string, domain: string, signal: AbortSignal) {
  const url = notes + '/' + encodeURIComponent(profile) + '/research';
  const search = new URLSearchParams({ evaluation_ref: evaluation });
  return decodeResearchBrief(await requestJson(url + '?' + search, { signal }), profile, evaluation, domain);
}
export async function readResearchEvidence(profile: string, revision: string, evidence: string, signal: AbortSignal) {
  const url = notes + '/' + encodeURIComponent(profile) + '/research/evidence/' + encodeURIComponent(evidence);
  const search = new URLSearchParams({ brief_revision: revision });
  return decodeResearchEvidence(await requestJson(url + '?' + search, { signal }), profile, revision, evidence);
}
export function researchImageUrl(profile: string, image: string) {
  return notes + '/' + encodeURIComponent(profile) + '/images/' + encodeURIComponent(image);
}
