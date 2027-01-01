import { originQuery, type PlanOrigin } from './planOrigin';
import { ApiError, requestJson } from '../../shared/api';
import { parseMaterialCollection, type MaterialSelection, object, parseEnvelope, parseHistory, parseRevision, parseSaveReceipt, parseWorkList, parseIdeaBoxList, uuid, WorkbenchContractError, type UseTarget, type WorkDocument } from './workbenchModel';
import { listAccounts as listCreationAccounts } from './assets/assetsApi';
import type { Identity } from './assets/assetsModel';
const base = '/ops/api/creation';
const post = (path: string, body: unknown) => requestJson(path, {
  method: 'POST',
  body
});
export async function listWorks(domain: string, signal?: AbortSignal) {
  return parseWorkList(await requestJson(`${base}/works?domainRef=${encodeURIComponent(domain)}`, {
    signal
  })).items;
}
export async function listIdeaBoxes(domain: string, signal?: AbortSignal) {
  return parseIdeaBoxList(await requestJson(`${base}/idea-boxes?domainRef=${encodeURIComponent(domain)}`, { signal })).items;
}
export async function readWork(id: string, signal?: AbortSignal) {
  const value = parseEnvelope(await requestJson(`${base}/works/${uuid(id)}`, {
    signal
  }));
  if (value.workId !== id) throw new WorkbenchContractError();
  return value;
}
export async function create(body: {
  requestId: string;
  domainRef: string;
  document: WorkDocument;
}, origin?: PlanOrigin) {
  return receipt(await post(`${base}/works` + originQuery(origin), body), body.requestId);
}
export async function save(id: string, body: {
  requestId: string;
  expectedRevision: string;
  document: WorkDocument;
}) {
  return receipt(await post(`${base}/works/${uuid(id)}/save`, body), body.requestId, id);
}
export async function place(id: string, body: {
  requestId: string;
  expectedRevision: string;
  canvasId: string;
  targets: UseTarget[];
}) {
  return receipt(await post(`${base}/works/${uuid(id)}/place`, body), body.requestId, id);
}
export async function restore(id: string, body: {
  requestId: string;
  expectedRevision: string;
  restoreRevision: string;
}) {
  return receipt(await post(`${base}/works/${uuid(id)}/restore`, body), body.requestId, id);
}
export async function resetWithdrawn(id: string, body: { requestId: string; expectedRevision: string }) {
  return receipt(await post(`${base}/works/${uuid(id)}/experience-reset`, body), body.requestId, id);
}
function receipt(value: unknown, requestId: string, workId?: string) {
  const r = parseSaveReceipt(value);
  if (r.requestId !== requestId || workId && r.workId !== workId) throw new WorkbenchContractError();
  if (r.outcome === 'stale') throw new ApiError({
    kind: 'http',
    status: 409,
    code: 'creation_stale'
  }, {
    error: {
      code: 'creation_stale'
    },
    receipt: r
  });
  return r;
}
export async function readRevision(id: string, revision: string, signal?: AbortSignal) {
  const item = parseRevision(await requestJson(`${base}/works/${uuid(id)}/revisions/${uuid(revision)}`, { signal }));
  if (item.id !== revision) throw new WorkbenchContractError();
  return item;
}
export async function history(id: string) {
  return parseHistory(await requestJson(`${base}/works/${uuid(id)}/revisions`)).items;
}
export async function resolveMaterials(body: {domainRef: string; selections: MaterialSelection[]; terms?: string[]}, signal?: AbortSignal) {
  return parseMaterialCollection(await requestJson(`${base}/sources/resolve`, {method: 'POST', body, signal}));
}
export interface DomainOption {
  domainRef: string;
  name: string;
}
export interface AccountOption {
  ref: string;
  name: string;
  platform: string;
  identity: Identity | null;
}
export async function domains(signal?: AbortSignal): Promise<DomainOption[]> {
  const r = object(await requestJson('/api/collection/management/domains', {
    signal
  }));
  if (!Array.isArray(r.items)) throw new WorkbenchContractError();
  return r.items.map(v => {
    const i = object(v);
    if (typeof i.name !== 'string') throw new WorkbenchContractError();
    return {
      domainRef: uuid(i.domainRef),
      name: i.name
    };
  });
}
export async function accounts(domain: string, signal?: AbortSignal): Promise<AccountOption[]> {
  const accounts = await listCreationAccounts(domain, signal);
  return accounts.map(item => ({ ref: item.accountRef, name: item.accountName, platform: item.platform, identity: item.identity }));
}
export function conflictReceipt(error: unknown) {
  if (error instanceof ApiError && error.failure.kind === 'http' && error.failure.status === 409) {
    const body = object(error.responseBody);
    if (body.receipt !== undefined) return parseSaveReceipt(body.receipt);
  }
  return null;
}
export class WorkbenchActionError extends Error {}

export function isLegacyReferenceUnavailable(error: unknown): boolean {
  return error instanceof ApiError &&
    error.failure.kind === 'http' &&
    error.failure.status === 409 &&
    error.failure.code === 'creation_legacy_reference_unavailable';
}

/** Human feedback is separate from the preserved invocation diagnostics. */
export function aiFailureText(code: string | null): string {
  const messages: Record<string, string> = {
    ai_creative_month_budget_exhausted: '创作 AI 本月额度不足，这次没有发送。可到 AI 设置调整上限后重新准备。',
    ai_creative_price_unavailable: '模型价格不完整，这次没有发送。请在 AI 设置补全价格后重新准备。',
    ai_creative_historic_spend_unknown: '本月有历史调用费用未知，这次没有发送。请先核对调用记录。',
    writing_output_invalid: '这次返回的建议暂时无法使用，正文没有改变。可调整要求后重新准备，也可以继续手写。',
    creation_ai_material_quote_forbidden: '候选直接引用了「只做参考」或「反例」的原句，已拦截。请调整材料后重新生成。',
    ai_output_invalid: '这次返回的建议暂时无法使用，正文没有改变。请核对调用用量后重新准备，也可以继续手写。',
    ai_source_unavailable: '选定材料的版本或可用性已变化，正文没有改变。请重新核对材料，再准备建议。',
    ai_dispatch_unknown: '尚不能确认这次调用的结果，用量仍占预留。请先核对调用记录，避免重复生成。',
    ai_cancelled_after_dispatch: '生成已取消，正文没有改变。已发生的调用用量仍会结算。',
    ai_configuration_stale: '模型配置或连接已经变化。请到AI设置核对后重新准备。',
    ai_adapter_rejected_before_dispatch: '请求未发出。请到AI设置核对模型能力与请求配置。',
    ai_input_limit_before_dispatch: '选定输入超过模型上限，请减少材料或调整配置后重新准备。',

    source_or_base_changed_before_dispatch: '选定材料或底稿已经变化，这次生成没有继续。请核对后重新准备。',
    creation_ai_source_unavailable: '所选材料或样板已经变化或暂不可用。请重新选择，再准备建议。',
    creation_ai_model_unavailable: '创作模型暂不可用，请到设置核对连接。当前输入仍保留，也可以继续手写。',
    model_secret_unavailable: '模型连接信息暂不可用，请到设置核对连接。当前输入仍保留。',
    provider_timeout: '生成等待超时，当前输入仍保留。请先刷新结果，核实后再决定是否重新准备。',
    provider_rate_limited: '模型服务暂时繁忙，当前输入仍保留。可稍后刷新结果或继续手写。',
    cancelled: '这次生成已取消，正文没有改变。可继续手写或重新准备建议。',
    cancelled_before_dispatch: '这次生成已取消，正文没有改变。可继续手写或重新准备建议。'
  };
  return code && messages[code] ? messages[code] : '这次没有生成可用建议，当前输入仍保留。请先刷新结果，或继续手写。';
}
export function aiStateText(state: string): string {
  const labels: Record<string, string> = {
    succeeded: '建议已返回',
    running: '处理中',
    queued: '等待处理',
    cancel_requested: '正在取消，请稍后刷新结果',
    cancelled: '已取消',
    failed: '生成失败'
  };
  return labels[state] ?? '结果暂未确认，请刷新查看';
}
export function errorText(error: unknown): string {
  if (error instanceof WorkbenchContractError) return '暂时无法读取创作结果，当前输入仍保留。请刷新核对。';
  if (error instanceof WorkbenchActionError) return error.message;
  if (error instanceof ApiError) {
    if (error.failure.kind === 'network' || error.failure.kind === 'invalid_response') return '结果尚未确认，当前输入仍保留。请核实后用原请求重试。';
    const code = error.failure.code;
    const messages: Record<string, string> = {
      creation_stale: '服务器已有新版本，请比较并选择保留方式。',
      creation_source_unavailable: '来源可用情况已变化，请回到材料核对。',
      creation_experience_reset_required: '经历已撤回。请先重新载入服务器版本，再继续编辑。',
      creation_experience_editor_reset_required: '本页编辑来自撤回前的版本，请丢弃旧编辑并使用服务器版本。',
      creation_writing_template_unavailable: '所选样板已更新、停用或来源不可用。请重新选择样板后再保存或开稿。',
      creation_idea_account_limit: '这个选题已关联三个账号，请先调整关联账号，当前编辑仍保留。',
      creation_idea_anchor: '此稿是选题框的来源稿，不能解除或换成其他选题；当前编辑仍保留。',
      creation_idea_not_found: '选题框已不可用，请重新读取并选择，当前编辑仍保留。',
      source_changed: '来源版本已变化，请重新读取并选取。',
      source_restricted: '来源已受限，不能继续引用。',
      source_unavailable: '来源暂不可读。',
      creation_not_connected: '创作暂时无法读取，当前输入仍保留。请稍后重试。',
      creation_storage_not_configured: '图片存储尚未配置，仍可继续写正文。',
      creation_legacy_reference_unavailable: '这份历史作品缺少当前所需的来源定位，原稿已保留，但暂不能安全打开。',
      creation_ai_model_unavailable: '创作模型尚不可用，仍可手写。',
      creation_ai_admission_denied: '当前运行条件尚未满足，请到AI设置核对开关、模型、额度和外发许可。当前输入仍保留。',
      creation_ai_stale: '当前稿件版本已更新，请重新读取后再试。',
      creation_ai_material_quote_forbidden: '这段含有「只做参考」或「反例」的原句，无法采用。请重新生成。',
      creation_ai_target_changed: '目标段已经变化。请返回正文，重新选择文字并生成。',
      creation_request_conflict: '这次操作与先前的内容不一致，请先刷新核对。当前输入仍保留。'
    };
    return code && messages[code] ? messages[code] : '操作未完成，当前输入仍保留。请稍后重试。';
  }
  return '操作未完成，当前输入仍保留。请稍后重试。';
}
/** Read the original request result before an explicitly requested resend. */
export async function requestReceipt(requestId: string): Promise<unknown | null> {
  try {
    const r = object(await requestJson(`${base}/requests/${uuid(requestId)}`));
    if (r.requestId !== requestId || r.kind !== 'work' || !('receipt' in r) || Object.keys(r).some(k => !['requestId', 'kind', 'receipt'].includes(k))) throw new WorkbenchContractError();
    return r.receipt;
  } catch (e) {
    if (e instanceof ApiError && e.failure.kind === 'http' && e.failure.status === 404) return null;
    throw e;
  }
}
export async function lookupWorkRequest(requestId: string, workId?: string) {
  const value = await requestReceipt(requestId);
  return value === null ? null : receipt(value, requestId, workId);
}
