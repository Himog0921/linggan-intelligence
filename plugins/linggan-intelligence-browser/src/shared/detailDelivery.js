const labels = {
  local: '已存本机', acknowledged: '已接纳', pending: '待本机交付', queued: '已入队',
  rejected: '未接纳', terminal: '未接纳', not_applicable: '本次无记录',
};

export function detailDelivery(lanes = {}) {
  const entries = [
    ['content', '笔记详情'], ['mediaSlots', '媒体观察'],
    ['comments', lanes.replies ? '主评' : '评论与回复'],
  ];
  if (lanes.replies) entries.push(['replies', '回复']);
  const states = entries.map(([key]) => lanes[key]).filter(value => value !== 'not_applicable');
  let state = 'pending';
  if (states.length && states.every(s => s === 'local')) state = 'local';
  else if (states.length && states.every(s => s === 'acknowledged')) state = 'acknowledged';
  else if (states.some(s => s === 'rejected' || s === 'terminal')) state = 'partial_delivery_failure';
  const summary = entries.map(([key, label]) => label + '：' + (labels[lanes[key]] || '状态未知')).join('；');
  const message = state === 'local' ? '已保存到本机，未提交平台。' : 'Linggan 接纳回执：' + summary;
  return { state, lanes, message };
}

// Only correct facts confirmed by this work's own detail receipt. Never infer
// a public zero from an empty result, or a local save from a missing receipt.
export function detailRecordFields(note) {
  const fields = {};
  const receipt = note.detailCapture?.comments;
  if (note.comments == null && note.publicCommentCount == null && note.noteId
      && receipt?.noteId === note.noteId && receipt.targetIdentity === 'matched'
      && receipt.state === 'complete' && receipt.stopReason === 'explicit_empty_state'
      && receipt.pageCommentCount === 0 && receipt.uniqueCollectedCount === 0) {
    Object.assign(fields, { comments: 0, publicCommentCount: 0, publicCommentCountKnown: true });
  }
  const lanes = note.lingganDetailPackageDelivery?.lanes;
  if (lanes && note.lingganDelivery?.delivery === 'local' && lanes.content === 'local') {
    const delivery = detailDelivery(lanes);
    if (delivery.state === 'local') {
      fields.lingganDetailPackageDelivery = delivery;
      if (note.syncStatus === 'pending') fields.syncStatus = 'local';
    }
  }
  return fields;
}
