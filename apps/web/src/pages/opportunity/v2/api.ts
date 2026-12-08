import { ApiError, requestJson } from '../../../shared/api';
import { bool, decode, type Json } from '../../../shared/decode';
import { mentionedWork, opportunityDetail, sourcePage, voice, weekPage } from './decode';
import type { CommentScope, CommentSort, MentionedWork, OpportunityDetail, SourcePage, Voice, WeekPage } from './types';

const base = '/api/local/opportunity/v2';
const domainPath = (domain: string) => `${base}/domains/${encodeURIComponent(domain)}`;
const problemPath = (domain: string, problem: string) => `${domainPath(domain)}/problems/${encodeURIComponent(problem)}`;

async function read<T>(path: string, parse: (root: Json) => T, signal?: AbortSignal): Promise<T> {
  return decode(await requestJson(path, { signal }), parse);
}

export function readV2Status(signal?: AbortSignal): Promise<boolean> {
  return read(`${base}/status`, row => bool(row, 'enabled'), signal);
}

export function readV2Week(domain: string, week: string, signal?: AbortSignal): Promise<WeekPage> {
  return read(`${domainPath(domain)}/weeks/${encodeURIComponent(week)}`, weekPage, signal);
}

export function readV2Detail(domain: string, problem: string, week?: string, signal?: AbortSignal): Promise<OpportunityDetail> {
  const query = week === undefined ? '' : `?${new URLSearchParams({ week })}`;
  return read(`${problemPath(domain, problem)}${query}`, opportunityDetail, signal);
}

interface PageQuery { cursor?: string | null; limit?: number }
interface CommentQuery extends PageQuery { scope?: CommentScope; sort?: CommentSort }

function pageQuery({ cursor, limit }: PageQuery): URLSearchParams {
  const query = new URLSearchParams();
  if (cursor !== null && cursor !== undefined) query.set('cursor', cursor);
  if (limit !== undefined) query.set('limit', String(limit));
  return query;
}

export function readV2Comments(domain: string, problem: string, options: CommentQuery = {}, signal?: AbortSignal): Promise<SourcePage<Voice>> {
  const query = pageQuery(options);
  if (options.scope) query.set('scope', options.scope);
  if (options.sort) query.set('sort', options.sort);
  return read(`${problemPath(domain, problem)}/comments?${query}`, row => sourcePage(row, voice), signal);
}

export function readV2Works(domain: string, problem: string, options: PageQuery = {}, signal?: AbortSignal): Promise<SourcePage<MentionedWork>> {
  return read(`${problemPath(domain, problem)}/works?${pageQuery(options)}`, row => sourcePage(row, mentionedWork), signal);
}

const messages: Readonly<Record<string, string>> = {
  opportunity_card_disabled: '机会卡当前未启用。',
  opportunity_v2_disabled: '机会卡新版当前未启用。',
  domain_not_found: '当前领域没有可读取的机会卡。',
  problem_not_found: '这个问题的详情已不可查看。问题可能已降为候选，或来源已撤回。',
  week_invalid: '无法识别所选周次。',
  query_invalid: '无法识别所选的读取条件。',
  invalid_cursor: '此页链接已失效，请返回第一页。',
  opportunity_snapshot_unavailable: '机会卡数据尚未生成。',
  opportunity_read_database_unavailable: '暂时无法读取机会卡，请稍后重试。',
  opportunity_read_snapshot_invalid: '机会卡数据暂时无法显示，请稍后重试。',
  read_model_not_connected: '机会卡读取服务暂未连接。',
  not_authenticated: '请先登录再操作。',
  pick_not_found: '找不到这条入选记录。',
  decision_not_found: '找不到这条决定。',
  request_identity_conflict: '请求标识已用于另一项操作。',
  opportunity_command_busy: '当前正在写入关联数据，请稍后重试。',
  claimed_by_other: '这个机会已被其他运营领取。',
  pick_not_claimable: '这个机会当前无法领取。',
  pick_withdrawn: '这个机会已撤回。',
  already_corrected: '这个机会已有一条未撤销的纠正。',
  backfill_already_claimed: '递补机会已被领取，无法撤销。',
  not_undoable: '这条决定当前无法撤销。',
  correction_note_required: '请选择原因并按要求填写说明。',
  dispute_target_invalid: '该作品不在这个问题的外部回答中。',
  opportunity_command_unavailable: '机会卡操作暂时不可用。',
};

export function readV2ErrorCode(error: unknown): string | null {
  return error instanceof ApiError && error.failure.kind === 'http' ? error.failure.code : null;
}

export function opportunityV2ErrorMessage(error: unknown): string {
  const code = readV2ErrorCode(error);
  const message = code !== null && Object.hasOwn(messages, code) ? messages[code] : undefined;
  return message ?? '暂时无法读取机会卡，请重试。';
}
