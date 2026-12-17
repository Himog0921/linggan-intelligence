// Only compare replies with a declared count for the same stable root.
export function replyCoverage(rows, selectedRoot) {
  const roots = new Map();
  const replies = new Map();
  for (const row of rows) {
    if (!row.commentId || row.qualityReason === 'synthetic_comment_id') continue;
    if (row.level === 1) roots.set(row.commentId, row);
    else if (row.rootCommentId) {
      if (!replies.has(row.rootCommentId)) replies.set(row.rootCommentId, new Set());
      replies.get(row.rootCommentId).add(row.commentId);
    }
  }
  return [...roots].map(([rootCommentId, row]) => {
    const expected = Number.isSafeInteger(row.reportedReplyCount) && row.reportedReplyCount >= 0
      ? row.reportedReplyCount : null;
    const observed = replies.get(rootCommentId)?.size || 0;
    const summary = { rootCommentId, expected, observed, missing: expected == null ? null : Math.max(0, expected - observed) };
    if (rootCommentId === selectedRoot) summary.observedIds = [...(replies.get(rootCommentId) || [])];
    return summary;
  });
}

export function repairFields(coverage) {
  const gaps = coverage.filter(item => item.missing > 0);
  const unknown = coverage.filter(item => item.expected == null).length;
  if (!gaps.length && !unknown) return [];
  return [{ name: 'repairRoot', type: 'select', label: '采集范围', options: [
    { value: '', label: '当前作品' + (unknown ? ' · ' + unknown + ' 楼回复数未知' : '') },
    ...gaps.map((item, i) => ({ value: item.rootCommentId,
      label: '补采 ' + (i + 1) + ' · 已有 ' + item.observed + '/' + item.expected + ' · 尾号 ' + item.rootCommentId.slice(-6) })),
  ] }];
}

export async function repairReplies(store, noteId, rootId, collect, shouldStop) {
  const lookup = async selected => (await store.coverage(noteId, selected)).find(row => row.rootCommentId === rootId);
  const { observedIds, ...before } = await lookup(rootId) || {};
  if (!before.missing) throw new Error('该楼已无已知缺口，请重新打开采集设置。');
  let reason;
  try {
    reason = await collect(new Set(observedIds));
  } finally {
    const after = await lookup();
    if (after) {
      const state = shouldStop() ? '已停止' : !after.missing ? '已补齐'
        : reason || (after.observed > before.observed ? '仍有缺口' : '未读到新回复');
      await store.recordRepair(noteId, rootId, { before, after, state, observedAt: Date.now() });
    }
  }
  const after = await lookup();
  if (!after) throw new Error('未找到原评论，请重新核对。');
  return { stopped: shouldStop(), repaired: after.missing === 0, total: after.observed - before.observed,
    repairMessage: '该楼回复 ' + before.observed + ' → ' + after.observed + ' / ' + after.expected
      + ' · ' + (after.missing ? reason || '仍缺 ' + after.missing + ' 条' : '已补齐') };
}
