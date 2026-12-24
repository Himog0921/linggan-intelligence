const DISPLAY_TIME = /^(?:刚刚|\d+\s*(?:秒|分钟|小时|天|周|个?月|年)前|(?:昨天|前天)(?:\s*\d{1,2}:\d{2})?|(?:(?:\d{4}[-/.年])?\d{1,2}[-/.月]\d{1,2}日?)(?:\s+\d{1,2}:\d{2}(?::\d{2})?)?)$/;

export function commentDisplayTime(value) {
  const text = String(value ?? '').trim();
  return DISPLAY_TIME.test(text) ? text : '';
}

export function commentEpoch(value) {
  if (!/^\d{10}(?:\d{3})?$/.test(String(value ?? ''))) return null;
  const timestamp = Number(value);
  return timestamp < 1e12 ? timestamp * 1000 : timestamp;
}

export function directReplyEvidence(record, rootId, commentId, normalizeId = value => String(value ?? '').trim()) {
  const id = normalizeId(record.replyToCommentId);
  const confirmed = id && id !== commentId && (record.replyTargetSource === 'platform_comment_id'
    // Older structured results could fall back to the root when the platform omitted the target.
    || (record.replyTargetSource == null && record.sourceTier === 'api' && id !== rootId));
  return {
    parentCommentId: confirmed ? id : '',
    replyToCommentId: confirmed ? id : '',
    replyTargetSource: confirmed ? 'platform_comment_id' : 'unconfirmed',
  };
}

export function observedReplyTarget(candidate, commentId, idPattern) {
  const id = String(candidate ?? '').trim();
  return id !== commentId && idPattern.test(id) ? id : '';
}
