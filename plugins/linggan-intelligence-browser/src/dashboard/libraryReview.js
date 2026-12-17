import { replyCoverage } from '../shared/replyCoverage.js';
import { normalizeXhsCommentId } from '../db/recordNormalization.js';

export const site = p => ({douyin:'抖音',xhs:'小红书'})[p] || '未知平台';
export const source = p => ({scheduled:'平台派发',manual:'本机手动'})[p] || '来源未知';
export const outcomeLabels = {complete:'成功',submitted:'已提交',partial:'部分',failed:'失败',skipped:'未执行',unknown:'未知',active:'进行中',stopped:'已停止'};
const interrupted = new Set(['manual_stop','risk_control','access_denied','collection_error','api_unobserved',
  'comment_page_failed','reply_page_failed','comment_collection_failed','no_progress','cursor_stalled','pagination_unknown']);

export function observationOutcome(record) {
  if (record.kind === 'metrics') return Object.values(record.values || {}).some(Number.isFinite) ? 'complete':'unknown';
  if (record.usable === false || record.observed == null) {
    if (record.stopReason === 'manual_stop') return 'stopped';
    return interrupted.has(record.stopReason) && record.stopReason !== 'api_unobserved' ? 'failed':'unknown';
  }
  if (record.partial || interrupted.has(record.stopReason) || record.unknown > 0) return 'partial';
  return 'complete';
}

export function runOutcome(run) {
  const good = run.itemsSucceeded > 0;
  const partial = run.commentObservation?.partial === true || run.itemsPartiallyCollected > 0 || run.partialVideos > 0;
  if (run.status === 'running' || run.status === 'paused') return 'active';
  if (partial || (good && (run.itemsFailed > 0 || run.unattempted > 0 || run.status !== 'done'))) return 'partial';
  if (run.status === 'failed') return 'failed';
  if (run.itemsPlanned > 0 && run.unattempted === run.itemsPlanned) return 'skipped';
  if (run.status === 'stopped') return 'stopped';
  if (run.itemsFailed > 0) return 'failed';
  return run.status === 'done' && good ? 'complete':'unknown';
}

export function healthGroups(records) {
  const groups = new Map();
  for (const r of records) {
    const key = JSON.stringify([r.platform,r.version,r.origin,r.entry]);
    if (!groups.has(key)) groups.set(key,{ key, platform:r.platform,version:r.version,origin:r.origin,entry:r.entry,
      counts:Object.fromEntries(Object.keys(outcomeLabels).map(k=>[k,0])), samples:[] });
    const g = groups.get(key);
    g.counts[r.outcome]++;
    g.samples.push(r);
  }
  return [...groups.values()];
}

// Keep replies whose parent was outside the captured page visible in their own group.
export function commentThreads(rows) {
  const groups = new Map();
  const normalized = rows.map(r=>{
    if (r.platform !== 'xhs') return r;
    return {...r,commentId:normalizeXhsCommentId(r.commentId),rootCommentId:normalizeXhsCommentId(r.rootCommentId)};
  });
  const coverage = new Map(replyCoverage(normalized).map(c=>[c.rootCommentId,c]));
  for (const r of normalized) {
    const root = r.level === 1 ? r.commentId : r.rootCommentId || r.parentCommentId || r.commentId;
    if (!groups.has(root)) groups.set(root,{root,coverage:coverage.get(root),children:[]});
    const g = groups.get(root);
    if (r.level === 1) g.parent = r;
    else g.children.push(r);
  }
  return [...groups.values()];
}
