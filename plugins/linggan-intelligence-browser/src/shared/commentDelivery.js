export function isReplyRecord(value = {}) {
  const commentId = String(value?.commentId || value?.id || '').trim();
  const parentId = String(value?.replyToCommentId || value?.parentCommentId || '').trim();
  if (parentId) return true;

  const level = Number(value?.level);
  if (Number.isFinite(level) && level > 1) return true;

  // The live XHS DOM fallback assigns every top-level comment its own identity as
  // rootCommentId.  Presence alone therefore does not make a record a reply.
  const rootId = String(value?.rootCommentId || '').trim();
  return Boolean(rootId && (!commentId || rootId !== commentId));
}

export function commentLanes(receipt, rows = []) {
  const comments = receipt?.delivery || 'unknown';
  const expected = rows.some(isReplyRecord);
  let replies = receipt?.replies?.delivery || 'not_applicable';
  if (expected && replies === 'not_applicable') replies = comments === 'local' ? 'local' : 'unknown';
  return { comments, replies };
}

export function manualCommentFeedback(result) {
  const receipt = result?.lingganDelivery;
  if (!receipt?.delivery || receipt.delivery === 'local') return null;
  const { comments, replies } = commentLanes(receipt, result.comments);
  const labels = {
    acknowledged: '已接纳', queued: '已入队', pending: '待交付',
    rejected: '未接纳', terminal: '未接纳',
  };
  const describe = state => labels[state] || '回执待确认';
  const hasReplies = replies !== 'not_applicable';
  return {
    text: '主评' + describe(comments) + (hasReplies ? '，回复' + describe(replies) : ''),
    accepted: comments === 'acknowledged' && (!hasReplies || replies === 'acknowledged'),
  };
}
