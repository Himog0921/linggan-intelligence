function toNonNegativeInt(value, fallback = 0) {
  const num = Number(value);
  if (!Number.isFinite(num) || num < 0) return fallback;
  return Math.floor(num);
}

export function buildDouyinSingleCommentRunPatch({
  stopped = false,
  totalComments = 0,
  note = {},
  observation,
} = {}) {
  const normalizedTotalComments = toNonNegativeInt(totalComments, 0);
  const contentId = String(note?.contentId || '').trim();
  const platformContentId = String(note?.platformContentId || '').trim();

  return {
    ...(observation ? { commentObservation: observation } : {}),
    itemsPlanned: 1,
    itemsSucceeded: stopped
      ? (normalizedTotalComments > 0 ? 1 : 0)
      : 1,
    itemsFailed: 0,
    totalComments: normalizedTotalComments,
    contentId,
    targetIds: [platformContentId].filter(Boolean),
  };
}

export function resolveDouyinSingleCommentUiTotal({
  maxTotal = 0,
} = {}) {
  const normalizedMaxTotal = toNonNegativeInt(maxTotal, 0);
  return normalizedMaxTotal > 0 ? normalizedMaxTotal : 0;
}

// Counts describe one run. A work's displayed count and a per-thread reply count
// have different meanings, so never combine them into an estimated remainder.
export function summarizeDouyinComments(comments, {
  collectionRunId, note, maxTotal, visibleOnly, confirmedEmpty, interruption, stopped,
}) {
  const roots = comments.filter(c => c.level === 1);
  const replies = new Map();
  for (const row of comments) {
    if (row.level === 1) continue;
    replies.set(row.rootCommentId, (replies.get(row.rootCommentId) || 0) + 1);
  }
  const replyGaps = [];
  for (const root of roots) {
    const observed = replies.get(root.commentId) || 0;
    const expected = root.reportedReplyCount;
    if (expected != null && expected > observed) {
      replyGaps.push({ rootCommentId: root.commentId, expected, observed });
    }
  }
  const reportedCount = Number.isSafeInteger(note.comments) && note.comments >= 0 ? note.comments : null;
  const pageCommentCount = confirmedEmpty ? 0 : reportedCount;
  const expectedCount = maxTotal > 0 ? Math.min(maxTotal, pageCommentCount ?? maxTotal) : pageCommentCount;
  const unknownReplyCounts = roots.filter(row => row.reportedReplyCount == null).length;
  const limited = maxTotal > 0 && comments.length >= maxTotal;
  let stopReason = 'comment_area_end';
  if (stopped) stopReason = 'manual_stop';
  else if (interruption) stopReason = interruption;
  else if (confirmedEmpty) stopReason = 'confirmed_empty';
  else if (visibleOnly) stopReason = 'visible_comments_only';
  else if (comments.some(row => row.qualityReason === 'synthetic_comment_id')) stopReason = 'identity_uncertain';
  else if (limited) stopReason = 'target_reached';
  else if (replyGaps.length) stopReason = 'reply_gap';
  else if (unknownReplyCounts) stopReason = 'reply_counts_unknown';
  else if (expectedCount == null) stopReason = 'total_unknown';
  else if (comments.length !== expectedCount) stopReason = 'count_mismatch';

  const partial = !['target_reached', 'comment_area_end', 'confirmed_empty'].includes(stopReason)
    || comments.length !== expectedCount;
  // Only 1..30 is a supported detail window. Larger local samples are not all-public reads.
  const collectionReceipt = maxTotal > 30 ? null : {
    scope: maxTotal > 0 ? 'detail_window' : 'all_public_comments',
    ...(maxTotal > 0 ? { requestedLimit: maxTotal } : {}),
    pageCommentCount, expectedCount, uniqueCollectedCount: comments.length,
    state: partial ? 'partial' : 'complete', stopReason,
  };
  return {
    collectionRunId, observedAt: Date.now(), requestedLimit: maxTotal || null,
    pageCommentCount, unknownReplyCounts, collectionReceipt, uniqueCollectedCount: comments.length,
    parentCount: roots.length, replyCount: comments.length - roots.length, replyGaps,
    stopReason, partial,
  };
}

export const COMMENT_STOP_REASONS = {
  target_changed: '作品已切换', confirmed_empty: '页面已确认暂无评论',
  explicit_empty_state: '页面已确认暂无评论',
  identity_uncertain: '评论标识缺失', reply_counts_unknown: '回复数待核对',
  count_mismatch: '数量待核对', total_unknown: '总数未知',
  cursor_stalled: '翻页停滞', no_new_comments: '连续两页无新增', pagination_unknown: '未确认末页',
  manual_stop: '已停止', visible_comments_only: '仅已加载', access_denied: '访问受限',
  reply_page_failed: '回复读取中断', comment_page_failed: '评论翻页中断',
  target_reached: '达到上限', reply_gap: '回复缺口', comment_area_end: '翻页结束',
};

export function commentObservationLabel(observation) {
  if (!observation) return '未记录';
  const { stopReason, parentCount, replyCount, replyGaps = [] } = observation;
  const gap = replyGaps.length && stopReason !== 'reply_gap' ? '，' + replyGaps.length + ' 处回复缺口' : '';
  const status = observation.libraryCoverageChanged ? '本机评论已删减' : (COMMENT_STOP_REASONS[stopReason] || '范围待核对');
  return status + ' · 主评 ' + parentCount + '，回复 ' + replyCount + gap;
}
