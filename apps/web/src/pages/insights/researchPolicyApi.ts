import { requestJson } from '../../shared/api';
import { bool, decode, field, obj, optBool, optStr, ShapeError, str, type Json } from '../../shared/decode';
import { choice, count, optionalReference, reference } from './topicsApi';

export const purposeOptions = [
  { value: 'operating', label: '经营研究' },
  { value: 'expression', label: '表达参考' },
  { value: 'disabled', label: '停用研究' },
] as const;
export type ResearchPurpose = typeof purposeOptions[number]['value'];
export type PolicyEdit = { purpose: ResearchPurpose; read: boolean; reason: string };

function url(domain: string) {
  return '/api/insights/domains/' + encodeURIComponent(domain) + '/research-policy';
}

function impactCount(row: Json, name: string) {
  const value = str(row, name);
  if (!/^\d+$/.test(value)) throw new ShapeError(name);
  return value;
}

function dispatchApproval(row: Json) {
  if (field(row, 'dispatch_approval') === null) return null;
  const approval = obj(row, 'dispatch_approval');
  const startsAt = str(approval, 'starts_at');
  const endsAt = str(approval, 'ends_at');
  const stoppedAt = optStr(approval, 'stopped_at');
  const stopReason = optStr(approval, 'stop_reason');
  const state = choice(approval, 'state', ['scheduled', 'active', 'expired', 'stopped', 'invalidated']);
  if (!Number.isFinite(Date.parse(startsAt)) || !Number.isFinite(Date.parse(endsAt))
    || Date.parse(startsAt) >= Date.parse(endsAt)
    || (state === 'stopped'
      ? stoppedAt === null || !Number.isFinite(Date.parse(stoppedAt)) || !stopReason?.trim()
      : stoppedAt !== null || stopReason !== null)) throw new ShapeError('dispatch_approval');
  return { state, startsAt, endsAt, stoppedAt, stopReason };
}

function policy(value: unknown, domain: string) {
  return decode(value, row => {
    if (reference(row, 'domain_ref') !== domain || bool(row, 'dispatch_enabled')) throw new ShapeError('policy identity');
    for (const name of ['policy_ref', 'revision', 'purpose', 'read_enabled']) field(row, name);
    const ref = optionalReference(row, 'policy_ref');
    const revision = count(row, 'revision');
    const purpose = row.purpose === null ? null : choice(row, 'purpose', ['operating', 'expression', 'disabled']);
    const read = optBool(row, 'read_enabled');
    const impact = obj(row, 'impact');
    const preview = str(row, 'preview');
    if (!preview.trim()
      || (ref === null ? revision !== null || purpose !== null || read !== null : revision === null || purpose === null || read === null)
      || (purpose === 'disabled' && read === true)) throw new ShapeError('policy version');
    return {
      domain, ref, revision, purpose, read, preview, approval: dispatchApproval(row),
      impact: {
        profiles: impactCount(impact, 'profiles'), tasks: impactCount(impact, 'tasks'),
        materials: impactCount(impact, 'materials'), enabledScope: bool(impact, 'enabled_scope'),
      },
    };
  });
}
export type ResearchPolicyData = ReturnType<typeof policy>;

export async function readResearchPolicy(domain: string, signal?: AbortSignal) {
  return policy(await requestJson(url(domain), { signal }), domain);
}

export async function putResearchPolicy(current: ResearchPolicyData, edit: PolicyEdit) {
  const saved = policy(await requestJson(url(current.domain), { method: 'PUT', body: {
    preview: current.preview, previous_policy_ref: current.ref,
    purpose: edit.purpose, read_enabled: edit.read, reason: edit.reason,
  } }), current.domain);
  if (!saved.ref || saved.purpose !== edit.purpose || saved.read !== edit.read) throw new ShapeError('policy receipt');
  return saved;
}
