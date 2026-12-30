import { originQuery, type PlanOrigin } from './planOrigin';
import { ApiError, requestJson, requestBinaryJson } from '../../shared/api';
import { parseTitleStatus, parseMaterialDocument, parseMaterialCollection, type MaterialSelection, type MaterialKind, object, parseAiStatus, parseAnchor, parseAsset, parseContext, parseEnvelope, parseExportRecord, parseFrozen, parseHistory, parsePreview, parseReadiness, parseRevision, parseSaveReceipt, parseSourceList, parseWorkList, parseIdeaBoxList, parseOpenedIdeaDrafts, parseDeskCardPosition, parseDeskCardPositions, parseDeskPosition, parseDeskPositions, uuid, WorkbenchContractError, type Citation, type UseTarget, type WorkDocument, type WritingAction, type WritingSelection } from './workbenchModel';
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
/** One draft for each account that has none under the idea, all or none. The same `requestId` sent again finds the drafts it made. */
export async function openIdeaDrafts(idea: string, body: { requestId: string; accountRefs: string[] }) {
  const opened = parseOpenedIdeaDrafts(await post(`${base}/idea-boxes/${uuid(idea)}/drafts`, body));
  if (opened.requestId !== body.requestId || opened.ideaRef !== idea) throw new WorkbenchContractError();
  return opened;
}
export async function deskPositions(domain: string, signal?: AbortSignal) {
  return parseDeskPositions(await requestJson(`${base}/desk/positions?domainRef=${encodeURIComponent(domain)}`, { signal })).items;
}
export async function saveDeskPosition(body: { domainRef: string; workId: string; x: number; y: number; width: number | null; height: number | null }) {
  return parseDeskPosition(await post(`${base}/desk/positions`, body));
}
export async function deskCardPositions(domain: string, signal?: AbortSignal) {
  return parseDeskCardPositions(await requestJson(`${base}/desk/card-positions?domainRef=${encodeURIComponent(domain)}`, { signal })).items;
}
export async function saveDeskCardPosition(body: { domainRef: string; workId: string; blockId: string; x: number; y: number }) {
  return parseDeskCardPosition(await post(`${base}/desk/card-positions`, body));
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
export async function materialFromCitation(domainRef: string, citation: Citation, signal?: AbortSignal) {
  const sourceKind = ['ocr', 'transcript', 'frame_text'].includes(citation.sourceKind) ? 'note' : citation.sourceKind;
  const sourceRef = sourceKind === 'note' ? citation.workRef : citation.sourceRef;
  if (!sourceRef) throw new WorkbenchContractError();
  const params = new URLSearchParams({domainRef, sourceKind, sourceRef, asOf: citation.asOf, blockRef: citation.blockRef, sourceVersion: citation.sourceVersion, citationSourceRef: citation.sourceRef, field: citation.field});
  if (citation.workRef) params.set('workRef', citation.workRef);
  const document = parseMaterialDocument(await requestJson(`${base}/sources/document?${params}`, {signal}));
  if (document.sourceRef !== sourceRef || document.sourceKind !== sourceKind) throw new WorkbenchContractError();
  return document;
}
export async function prepareMaterials(body: {
  domainRef: string; title: string; angle: string; topicRef?: string | null; terms?: string[]; outline?: string[];
}, signal?: AbortSignal) {
  return parseMaterialCollection(await requestJson(`${base}/sources/prepare`, {method: 'POST', body, signal}));
}
export async function searchMaterials(query: {domainRef: string; query: string; kind?: MaterialKind; cursor?: number}, signal?: AbortSignal) {
  const params = new URLSearchParams({domainRef: query.domainRef, query: query.query});
  if (query.cursor !== undefined) params.set('cursor', String(query.cursor));
  if (query.kind !== undefined) params.set('kind', query.kind);
  return parseMaterialCollection(await requestJson(`${base}/sources/documents?${params}`, {signal}));
}
export async function resolveMaterials(body: {domainRef: string; selections: MaterialSelection[]; terms?: string[]}, signal?: AbortSignal) {
  return parseMaterialCollection(await requestJson(`${base}/sources/resolve`, {method: 'POST', body, signal}));
}
export async function sources(query: {
  domainRef: string;
  kind?: string;
  query: string;
  cursor?: number;
}, signal?: AbortSignal) {
  const params = new URLSearchParams({
    domainRef: query.domainRef,
    query: query.query
  });
  if (query.kind) params.set('kind', query.kind);
  if (query.cursor !== undefined) params.set('cursor', String(query.cursor));
  return parseSourceList(await requestJson(`${base}/sources?${params}`, {
    signal
  }));
}
export async function source(domain: string, item: {
  asOf: string;
  sourceVersion: string;
  blockRef: string;
  sourceKind: string;
  sourceRef: string;
  workRef: string | null;
  field: string;
}, signal?: AbortSignal) {
  const q = new URLSearchParams({
    domainRef: domain,
    field: item.field,
    blockRef: item.blockRef,
    sourceVersion: item.sourceVersion,
    asOf: item.asOf
  });
  if (item.workRef) q.set('workRef', item.workRef);
  const result = parseContext(await requestJson(`${base}/sources/${item.sourceKind}/${uuid(item.sourceRef)}?${q}`, { signal }));
  if (result.item.blockRef !== item.blockRef || result.item.asOf !== item.asOf || result.item.sourceVersion !== item.sourceVersion || result.item.sourceRef !== item.sourceRef || result.item.field !== item.field || result.item.workRef !== item.workRef) throw new WorkbenchContractError();
  return result;
}
export async function anchor(body: {
  asOf: string;
  blockRef: string;
  domainRef: string;
  sourceKind: string;
  sourceRef: string;
  workRef: string | null;
  field: string;
  sourceVersion: string;
  start: number;
  end: number;
}) {
  const result = parseAnchor(await post(`${base}/sources/validate`, body));
  if (result.citation.blockRef !== body.blockRef || result.citation.asOf !== body.asOf || result.citation.sourceVersion !== body.sourceVersion || result.citation.sourceRef !== body.sourceRef || result.citation.field !== body.field || result.citation.start !== body.start || result.citation.end !== body.end) throw new WorkbenchContractError();
  return result;
}
export async function qualifyCitation(domainRef: string, citation: Citation) {
  const { asOf, blockRef, sourceKind, sourceRef, workRef, field, sourceVersion, start, end } = citation;
  const result = await anchor({ asOf, blockRef, sourceKind, sourceRef, workRef, field, sourceVersion, start, end, domainRef });
  return result.textHash === citation.textHash && JSON.stringify(result.citation.location) === JSON.stringify(citation.location);
}
export async function uploadAsset(id: string, file: File, requestId: string) {
  const record = parseAsset(await requestBinaryJson(`${base}/works/${uuid(id)}/assets`, file, {
    method: 'POST',
    contentType: file.type,
    requestId
  }));
  if (record.workId !== id) throw new WorkbenchContractError();
  return record;
}
export async function freeze(id: string, body: {
  requestId: string;
  expectedRevision: string;
  rendererVersion: string;
  fontVersion: string;
}) {
  const result = parseFrozen(await post(`${base}/works/${uuid(id)}/exports`, body));
  if (result.export.workId !== id || result.revision.id !== body.expectedRevision || result.export.revisionId !== body.expectedRevision) throw new WorkbenchContractError();
  return result;
}
export async function upload(id: string, pageId: string, blob: Blob) {
  const record = parseExportRecord(await requestBinaryJson(`${base}/exports/${uuid(id)}/pages/${uuid(pageId)}`, blob, {
    method: 'PUT',
    contentType: 'image/png'
  }));
  if (record.id !== id || !record.pages.some(p => p.pageId === pageId)) throw new WorkbenchContractError();
  return record;
}
export async function finalize(id: string, body: {
  requestId: string;
}) {
  const record = parseExportRecord(await post(`${base}/exports/${uuid(id)}/finalize`, body));
  if (record.id !== id) throw new WorkbenchContractError();
  return record;
}
export async function retry(id: string, body: {
  requestId: string;
}) {
  const result = parseFrozen(await post(`${base}/exports/${uuid(id)}/retry`, body));
  if (result.export.id !== id || result.export.revisionId !== result.revision.id) throw new WorkbenchContractError();
  return result;
}
export async function fail(id: string, body: {
  requestId: string;
  code: string;
}) {
  const record = parseExportRecord(await post(`${base}/exports/${uuid(id)}/fail`, body));
  if (record.id !== id) throw new WorkbenchContractError();
  return record;
}
export async function readiness(signal?: AbortSignal) {
  return parseReadiness(await requestJson(`${base}/ai/readiness`, {
    signal
  }));
}
export async function titleReadiness(signal?: AbortSignal) {
  return parseReadiness(await requestJson(`${base}/ai/title-readiness`, {signal}));
}
export async function titlePreview(body: {previewRef:string; workRef:string; expectedRevision:string; configRef:string}) {
  const raw = object(await post(`${base}/ai/preview`, {...body, action:'title_ideas', citations:[], paragraphIds:[], selection:null, instruction:''}));
  if (raw.action !== 'title_ideas' || typeof raw.outboundSystem !== 'string') throw new WorkbenchContractError();
  return parsePreview({...raw, action:'draft'});
}
export async function titleExecute(body: {requestId:string; previewRef:string; expectedRevision:string; confirmedInputHash:string; budgetTokens:number; confirmed:boolean}) {
  const result = parseTitleStatus(await post(`${base}/ai/requests`, body));
  if (result.requestId !== body.requestId) throw new WorkbenchContractError();
  return result;
}
export async function titleStatus(id: string) {
  const result = parseTitleStatus(await requestJson(`${base}/ai/requests/${uuid(id)}`));
  if (result.requestId !== id) throw new WorkbenchContractError();
  return result;
}
export async function cancelTitle(id: string) {
  const result = parseTitleStatus(await post(`${base}/ai/requests/${uuid(id)}/cancel`, {}));
  if (result.requestId !== id) throw new WorkbenchContractError();
  return result;
}
export async function adoptTitle(id: string, body: {requestId:string; expectedRevision:string; kind:'cover'|'note'; index:number}) {
  return receipt(await post(`${base}/ai/requests/${uuid(id)}/adopt-title`, body), body.requestId);
}
export async function preview(body: {
  draftContextExcerptIds?: string[];
  previewRef: string;
  workRef: string;
  expectedRevision: string;
  action: WritingAction;
  configRef: string;
  citations: Citation[];
  paragraphIds: string[];
  selection: WritingSelection | null;
  instruction: string;
}) {
  return parsePreview(await post(`${base}/ai/preview`, body));
}
export async function execute(body: {
  requestId: string;
  previewRef: string;
  expectedRevision: string;
  confirmedInputHash: string;
  budgetTokens: number;
  confirmed: boolean;
}) {
  const r = parseAiStatus(await post(`${base}/ai/requests`, body));
  if (r.requestId !== body.requestId) throw new WorkbenchContractError();
  return r;
}
export async function aiStatus(id: string, signal?: AbortSignal) {
  const r = parseAiStatus(await requestJson(`${base}/ai/requests/${uuid(id)}`, {
    signal
  }));
  if (r.requestId !== id) throw new WorkbenchContractError();
  return r;
}
export async function cancel(id: string) {
  return parseAiStatus(await post(`${base}/ai/requests/${uuid(id)}/cancel`, {}));
}
export async function adopt(id: string, body: {
  requestId: string;
  expectedRevision: string;
  paragraphIndices: number[] | null;
  rewriteText?: string;
  draftEdits?: { index: number; text: string }[];
  pageIndices: number[] | null;
  adoptTitle: boolean;
}) {
  return receipt(await post(`${base}/ai/requests/${uuid(id)}/adopt`, body), body.requestId);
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
    if (r.requestId !== requestId || !['work', 'asset', 'export'].includes(String(r.kind)) || !('receipt' in r) || Object.keys(r).some(k => !['requestId', 'kind', 'receipt'].includes(k))) throw new WorkbenchContractError();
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
export async function lookupExportRequest(requestId: string) {
  const value = await requestReceipt(requestId);
  return value === null ? null : parseFrozen(value);
}
export async function readExport(id: string) {
  const record = parseExportRecord(await requestJson(`${base}/exports/${uuid(id)}`));
  if (record.id !== id) throw new WorkbenchContractError();
  return record;
}
