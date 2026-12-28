import { isRecord, requestJson } from '../../../shared/api';
import { bool, decode, list, num, obj, optBool, optNum, optObj, optStr, str, strList } from '../../../shared/decode';
import { REASONS } from './researchModel';
import type { CommentKey } from './studyApi';

const root = '/api/local/comment-research/v2';
function read(path: string, domain: string, fields: Record<string, string> = {}, signal?: AbortSignal) {
  return requestJson(`${root}${path}?${new URLSearchParams({ domainRef: domain, ...fields })}`, { signal });
}
export const detailReasons: Record<string, string> = {
  ...REASONS,
  source_unavailable: '来源不可用', workAuthorUnknown: '作品作者未知', creatorVoice: '创作者本人评论',
  sourceRestricted: '来源受限', bodyUnavailable: '正文不可用', textNotResearchable: '评论文本不可研究',
  comment_l1_unavailable: 'L1 尚不可用', comment_catalog_too_large: '领域需求目录超过全量处理上限',
  comment_embedding_unavailable: '本机向量暂不可用', comment_recall_input_changed: '评论在召回后发生变化，稍后重试',
  comment_consolidation_no_pairs: '没有可比较的需求配对', unit_output_invalid: '单元输出无效',
  comment_consolidation_pilot_scope: '请提交运行配置指定的试跑批次',
  comment_consolidation_pilot_origin_ineligible: '该批次尚未结束、没有新增候选或不属于当前领域',
  comment_consolidation_pilot_already_linked: '该批次已有整理记录，请刷新查看',
  comment_consolidation_pilot_requires_vectors: '试跑需要先启用需求定义向量',
  comment_vectors_pending: '等待当前需求补齐向量',
  task_comment_problem_consolidation_off: '候选整理任务已暂停',
  daily_budget_unconfigured: '当前任务未配置额度',
  unit_truncated: '单元输出被截断', target_missing: '缺少这条评论的结果', target_invalid: '评论结果无效',
  global_off: '全局 AI 已暂停', executor_off: 'AI 执行器已暂停',
  task_comment_understanding_off: '评论理解任务已暂停', model_connection_billing_paused: '连接因计费问题暂停',
  daily_budget_exhausted: '已用完当日额度',
  egress_not_approved: '作品材料未授权外发', comment_egress_not_approved: '评论材料未授权外发',
  waiting_l1: '等待作品底稿', previous_dispatch: '此前已派发', already_queued: '已有研究任务',
  dispatch_unresolved: '此前发送状态待对账', already_researched: '已有有效研究结果',
  target_all_signals_invalid: '各项信号均未通过原声检查',
};
export function why(code: string) { return detailReasons[code] ?? '请查看任务设置或执行记录'; }
export type ResearchRun = Awaited<ReturnType<typeof readRuns>>['runs'][number];
function pairBasis(row: Record<string, unknown> | null) {
  if (!row) return null;
  function dimension(key: string) {
    const value = obj(row!, key);
    return { relation: str(value, 'relation'), leftField: optStr(value, 'leftField'), rightField: optStr(value, 'rightField') };
  }
  return { actor: dimension('actor'), goal: dimension('goal'), barrier: dimension('barrier') };
}

export async function readRuns(domain: string, signal?: AbortSignal) {
  return decode(await read('/runs', domain, {}, signal), row => ({
    runs: list(row, 'runs', item => {
      // CONTRACT §1：以下四项是可选增量；旧服务缺失时为 null，记录表显示「—」。
      const units = optObj(item, 'unitCounts'), outcomes = optObj(item, 'outcomes');
      const counts = units && [optNum(units, 'completed'), optNum(units, 'failed'), optNum(units, 'pending')];
      const results = outcomes && [optNum(outcomes, 'signals'), optNum(outcomes, 'needsContext'), optNum(outcomes, 'noSignal')];
      return { batchRef: str(item, 'batchRef'), createdAt: str(item, 'createdAt'),
        state: str(item, 'state'), unitCount: num(item, 'unitCount'), cancelRequested: bool(item, 'cancelRequested'),
        targetCount: optNum(item, 'targetCount'), workCount: optNum(item, 'workCount'),
        // 后端实际还返回 cancelled（含 skipped），四项之和 = unitCount；旧服务没有该键时按 0。
        unitCounts: counts && counts.every(value => value != null) ? { completed: counts[0]!, failed: counts[1]!, pending: counts[2]!, cancelled: optNum(units!, 'cancelled') ?? 0 } : null,
        outcomes: results && results.every(value => value != null) ? { signals: results[0]!, needsContext: results[1]!, noSignal: results[2]! } : null };
    }),
    consolidationTaskRevision: num(row, 'consolidationTaskRevision'),
    consolidationPilotOnly: optBool(row, 'consolidationPilotOnly') ?? false,
    consolidationPilotBatchRef: optStr(row, 'consolidationPilotBatchRef'),
    reviewDefinitions: Object.fromEntries(Object.entries(optObj(row, 'reviewDefinitions') ?? {}).map(([ref, value]) => {
      if (!isRecord(value)) throw new Error('需求定义格式无效');
      return [ref, { label: str(value, 'label'), actor: optStr(value, 'actor'), goal: str(value, 'goal'), barrier: str(value, 'barrier'), current: optBool(value, 'current') ?? true }];
    })),
    consolidations: list(row, 'consolidations', item => ({ batchRef: str(item, 'batchRef'), createdAt: str(item, 'createdAt'),
      state: str(item, 'state'), failureCode: optStr(item, 'failureCode'), researchBatchRef: optStr(item, 'researchBatchRef'),
      kind: optStr(item, 'kind'), waitReason: optStr(item, 'waitReason'), nextAttemptAt: optStr(item, 'nextAttemptAt'),
      judgmentOnly: optBool(item, 'judgmentOnly') ?? false,
      invocationRef: optStr(item, 'invocationRef'), reviewContract: optBool(item, 'reviewContract') ?? false,
      fixedEvaluation: optBool(item, 'fixedEvaluation') ?? false,
      reviewFailure: optStr(item, 'reviewFailure'), askedPairs: optNum(item, 'askedPairs'),
      pairReviews: optObj(item, 'pairReviews') ?? {},
      pairReceipts: item.pairReceipts == null ? null : list(item, 'pairReceipts', pair => ({
        pairKey: str(pair, 'pairKey'), problemRefs: strList(pair, 'problemRefs'),
        status: str(pair, 'status'), verdict: optStr(pair, 'verdict'), code: optStr(pair, 'code'), modelVerdict: optStr(pair, 'modelVerdict'),
        narrowerSide: optStr(pair, 'narrowerSide'), basis: pairBasis(optObj(pair, 'basis')),
      })),
      unmappedPairEntries: optNum(item, 'unmappedPairEntries') ?? (optObj(item, 'output') ? optNum(obj(item, 'output'), 'unmappedPairEntries') : null),
      redirects: optObj(item, 'output') ? optNum(obj(item, 'output'), 'redirects') : null })),
  }));
}
export async function readRun(domain: string, batch: string, signal?: AbortSignal) {
  return decode(await read(`/runs/${encodeURIComponent(batch)}`, domain, {}, signal), row => {
    if (str(row, 'batchRef') !== batch) throw new Error('运行回执不一致');
    const usage = obj(row, 'usage');
    return {
      cancelRequested: bool(row, 'cancelRequested'),
      retrySelections: list(row, 'retrySelections', item => ({ sourceRef: str(item, 'sourceRef'),
        observationRole: str(item, 'observationRole'), commentKey: { workRef: str(item, 'workRef'), commentExternalId: str(item, 'commentExternalId') } })),
      units: list(row, 'units', item => {
        // CONTRACT 第二轮 §7：workTitle / outcomes 是可选增量；旧服务缺失或单元未成功时为 null。
        const outcomes = optObj(item, 'outcomes');
        const results = outcomes && [optNum(outcomes, 'signals'), optNum(outcomes, 'needsContext'), optNum(outcomes, 'noSignal')];
        return { unitRef: str(item, 'unitRef'), workRef: str(item, 'workRef'), workTitle: optStr(item, 'workTitle'), state: str(item, 'state'),
          failureCode: optStr(item, 'failureCode'), waitReason: optStr(item, 'waitReason'),
          nextAttemptAt: optStr(item, 'nextAttemptAt'), targetCount: num(item, 'targetCount'),
          outcomes: results && results.every(value => value != null) ? { signals: results[0]!, needsContext: results[1]!, noSignal: results[2]! } : null };
      }),
      targets: list(row, 'targets', item => ({ state: str(item, 'state'), failureCode: optStr(item, 'failureCode'), count: num(item, 'count') })),
      usage: { calls: num(usage, 'modelCalls'), input: num(usage, 'inputTokens'), output: num(usage, 'outputTokens') },
    };
  });
}
function problemSummary(row: Record<string, unknown>) {
  return { problemRef: str(row, 'problemRef'), label: str(row, 'label'), state: str(row, 'state'), authors: num(row, 'authorCount') };
}
function catalogRow(row: Record<string, unknown>) {
  // summary 是 CONTRACT §2 的可选增量；缺失或 null 时卡片不显示描述行。
  return { ...problemSummary(row), comments: num(row, 'commentCount'), works: num(row, 'workCount'), lastResearchedAt: optStr(row, 'lastResearchedAt'), summary: optStr(row, 'summary') };
}
export type ProblemCatalogRow = ReturnType<typeof catalogRow>;
export async function readProblems(domain: string, signal?: AbortSignal) {
  return decode(await read('/problems', domain, {}, signal), row => list(row, 'problems', catalogRow));
}
export async function readProblem(domain: string, problem: string, signal?: AbortSignal) {
  return decode(await read(`/problems/${encodeURIComponent(problem)}`, domain, {}, signal), row => ({
    ...catalogRow(row), actor: optStr(row, 'actor'), goal: str(row, 'goal'), barrier: str(row, 'barrier'),
    context: optStr(row, 'context'), redirectedFrom: optStr(row, 'redirectedFrom'),
    evidence: list(row, 'evidence', item => ({ requestRef: str(item, 'requestRef'), workRef: str(item, 'workRef'), workTitle: str(item, 'workTitle'),
      commentExternalId: str(item, 'commentExternalId'), proposition: str(item, 'proposition'), quote: str(item, 'quote') })),
    history: list(row, 'history', item => ({ redirectRef: str(item, 'redirectRef'), from: str(item, 'fromLabel'), to: str(item, 'toLabel'),
      createdAt: str(item, 'createdAt'), revokedAt: optStr(item, 'revokedAt') })),
  }));
}
export async function readLatest(domain: string, workRef: string, sourceRef: string, signal?: AbortSignal) {
  const reply = await read('/latest', domain, { workRef, sourceRef }, signal);
  if (reply === null) return null;
  return decode(reply, row => {
    const result = optObj(row, 'result'), context = result && optObj(result, 'workContext');
    return { state: str(row, 'state'), batchRef: str(row, 'batchRef'), failureCode: optStr(row, 'failureCode'),
      result: result && { requestRef: str(result, 'requestRef'), outcome: str(result, 'outcome'), reason: optStr(result, 'reason'),
        summary: context && optStr(context, 'summary'),
        signals: list(result, 'signals', item => { const problem = optObj(item, 'problem');
          return { kind: str(item, 'kind'), proposition: str(item, 'proposition'), quote: str(item, 'quote'), problem: problem && problemSummary(problem) };
        }) }
    };
  });
}

export async function readAutomation(domain: string, before: string | null, signal?: AbortSignal) {
  return decode(await read('/automation', domain, before ? { before } : {}, signal), row => {
    if (str(obj(row, 'setting'), 'domainRef') !== domain) throw new Error('自动研究清单领域不一致');
    return {
      nextBefore: optStr(row, 'nextBefore'),
      selections: list(row, 'selections', item => ({
        selectionRef: str(item, 'selectionRef'), scheduledAt: str(item, 'scheduledAt'),
        generatedAt: str(item, 'generatedAt'), targetCount: num(item, 'targetCount'),
        submissionCounts: optObj(item, 'submissionCounts') ?? {},
        submissionReasons: item.submissionReasons === undefined ? [] : strList(item, 'submissionReasons'),
        batchRefs: item.batchRefs === undefined ? [] : strList(item, 'batchRefs'),
      })),
    };
  });
}
export async function readAutomationSelection(domain: string, selectionRef: string, signal?: AbortSignal): Promise<{ commentKey: CommentKey }[]> {
  return decode(await read(`/automation/selections/${encodeURIComponent(selectionRef)}`, domain, {}, signal), row => {
    if (str(row, 'domainRef') !== domain || str(row, 'selectionRef') !== selectionRef) throw new Error('自动清单范围不一致');
    return list(row, 'selections', item => ({
      commentKey: { workRef: str(item, 'workRef'), commentExternalId: str(item, 'commentExternalId') },
    }));
  });
}
