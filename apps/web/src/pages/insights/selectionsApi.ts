import { requestJson } from '../../shared/api';
import { bool, decode, list, optStr, ShapeError, str, strList, type Json } from '../../shared/decode';
import { choice, count, optionalReference, reference, topicEvidence } from './topicsApi';

function url(ref: string) {
  return '/api/insights/selections/' + encodeURIComponent(ref);
}

function selectionInput(row: Json) {
  return {
    slot_key: str(row, 'slot_key'), plan_ref: reference(row, 'plan_ref'),
    revision_ref: reference(row, 'revision_ref'), fragment_key: str(row, 'fragment_key'),
    note: optStr(row, 'note'),
  };
}
export type SelectionInput = ReturnType<typeof selectionInput>;

function plan(row: Json) {
  return {
    ref: reference(row, 'plan_ref'), revision: reference(row, 'revision_ref'),
    task: reference(row, 'task_ref'), profile: optionalReference(row, 'profile_ref'), angle: str(row, 'angle'),
    state: choice(row, 'state', ['ready', 'partial', 'pending_verification']),
    fragments: list(row, 'fragments', fragment => ({
      key: str(fragment, 'fragment_key'), slot: str(fragment, 'slot_key'),
      label: str(fragment, 'label'), text: str(fragment, 'text'), evidence: list(fragment, 'evidence', topicEvidence),
      crossWork: fragment.cross_work_changes === undefined ? [] : list(fragment, 'cross_work_changes', change => ({
        profile: optionalReference(change, 'profile_ref'), changed: str(change, 'changed'),
        retained: strList(change, 'retained_fragment_keys'),
      })),
    })),
  };
}
export type SelectionPlan = ReturnType<typeof plan>;
export type SelectionFragment = SelectionPlan['fragments'][number];

function selection(value: unknown, ref: string) {
  return decode(value, row => {
    const version = count(row, 'version');
    if (reference(row, 'selection_ref') !== ref || version === null) throw new ShapeError('selection identity');
    return {
      version,
      items: list(row, 'items', item => ({
        ...selectionInput(item), state: choice(item, 'state', ['available', 'unavailable']),
        label: optStr(item, 'label'), text: optStr(item, 'text'),
        evidence: list(item, 'evidence', topicEvidence),
      })),
      options: list(row, 'options', plan),
      changes: list(row, 'changes', change => ({
        task: optionalReference(change, 'task_ref'), key: str(change, 'fragment_key'), slot: str(change, 'slot_key'),
        before: optStr(change, 'before'), after: optStr(change, 'after'), reason: str(change, 'reason'),
        kept: bool(change, 'kept'), gap: optStr(change, 'gap'), actions: strList(change, 'allowed_actions'),
      })),
      gaps: list(row, 'gaps', gap => ({
        key: str(gap, 'gap_key'), component: optStr(gap, 'component_key'), profile: optionalReference(gap, 'profile_ref'),
        label: str(gap, 'label'),
      })),
      actions: strList(row, 'allowed_actions'),
    };
  });
}
export type Selection = ReturnType<typeof selection>;

export async function readSelection(ref: string, signal: AbortSignal) {
  return selection(await requestJson(url(ref), { signal }), ref);
}

export async function saveSelection(ref: string, version: number, items: SelectionInput[]) {
  return selection(await requestJson(url(ref), { method: 'PUT', body: {
    version,
    items: items.map(({ slot_key, plan_ref, revision_ref, fragment_key, note }) => ({
      slot_key, plan_ref, revision_ref, fragment_key, ...(note === null ? {} : { note }),
    })),
  } }), ref);
}

export async function requestSelectionResearch(ref: string, version: number, gap: string) {
  return decode(await requestJson(url(ref) + '/research', { method: 'POST', body: { version, gap_key: gap } }), row => {
    if (str(row, 'gap_key') !== gap) throw new ShapeError('gap_key');
    return {
      ref: reference(row, 'request_ref'),
      status: choice(row, 'status', ['pending', 'fulfilled']),
    };
  });
}
