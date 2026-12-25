const ALL_REPLIES_STORAGE_KEY = 'lgbbb.dialog.allReplies';

export function readRememberedAllReplies(fallback = false) {
  try {
    const raw = globalThis.localStorage?.getItem(ALL_REPLIES_STORAGE_KEY);
    if (raw === '1') return true;
    if (raw === '0') return false;
  } catch {
    // ignore storage failures in restricted contexts
  }
  return Boolean(fallback);
}

export function writeRememberedAllReplies(enabled) {
  try {
    globalThis.localStorage?.setItem(ALL_REPLIES_STORAGE_KEY, enabled ? '1' : '0');
  } catch {
    // ignore
  }
}

const replyField = allReplies => ({
  name: 'allReplies', label: '展开更多回复', type: 'checkbox', defaultValue: allReplies,
});

export function commentFields({ scan = false, allReplies = false } = {}) {
  return [
    { name: 'maxTotal', label: scan ? '扫描评论上限' : '评论上限', type: 'number', min: 0, placeholder: '留空或填 0 表示不限' },
    replyField(allReplies),
  ];
}

export function batchFields({ max, count, topLikes = true, withComments = false, withDepth = false, allReplies = false }) {
  const fields = [
    { name: 'maxCount', label: '作品数（1–' + max + '）', type: 'number', defaultValue: count, min: 1, max,
      quickOptions: [5, 10, 20, 50].filter(n => n <= max) },
  ];
  if (topLikes) fields.push({ name: 'topByLikes', label: '高赞优先', type: 'checkbox' });
  if (withComments) fields.push({
    name: 'maxCommentsPerVideo', label: '每条作品的评论上限', type: 'number', min: 0,
    placeholder: '留空或填 0 表示不限', quickOptions: [20, 50, 100, 0],
  });
  if (withDepth) fields.push(replyField(allReplies));
  fields.push({ name: 'reviewTargets', label: '核对名单或按链接筛选', type: 'checkbox' });
  return fields;
}
