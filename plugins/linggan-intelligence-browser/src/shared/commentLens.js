const QUESTION_PATTERN = /[?？]|怎么|如何|请问|哪里买|哪买|求推荐|求链接|求教程|求问|避雷|踩坑|好用吗|值得吗|多少钱|怎么选|有没有|可以吗|啥牌子|什么牌子|链接/;

export const COMMENT_LENS_MODES = [
  { id: 'all', label: '全部' },
  { id: 'high_likes', label: '高赞' },
  { id: 'questions', label: '提问/求助' },
  { id: 'author_replies', label: '作者参与' },
  { id: 'with_images', label: '带图' },
  { id: 'with_gaps', label: '有回复缺口' },
  { id: 'latest_added', label: '最新新增' },
];

export function isQuestionComment(row = {}) {
  return QUESTION_PATTERN.test(String(row.text || ''));
}

export function isAuthorComment(row = {}, note = null) {
  if (!note) return false;
  const noteAuthorId = String(note.authorPlatformId || note.authorId || '').trim();
  const rowAuthorId = String(row.authorId || '').trim();
  if (noteAuthorId && rowAuthorId && noteAuthorId === rowAuthorId) return true;
  const noteAuthorName = String(note.authorName || '').trim();
  const rowAuthorName = String(row.author || row.authorName || '').trim();
  return Boolean(noteAuthorName && rowAuthorName && noteAuthorName === rowAuthorName);
}

export function hasCommentImage(row = {}) {
  if (Array.isArray(row.images) && row.images.length > 0) return true;
  if (Array.isArray(row.pictures) && row.pictures.length > 0) return true;
  if (row.imageUrl || row.image) return true;
  return false;
}

function threadRows(thread) {
  return [thread.parent, ...(thread.children || [])].filter(Boolean);
}

function maxThreadLikes(thread) {
  let max = -1;
  for (const row of threadRows(thread)) {
    const likes = Number(row.likes);
    if (Number.isFinite(likes) && likes > max) max = likes;
  }
  return max;
}

export function computeHighLikeThreshold(threads = []) {
  const likes = [];
  for (const thread of threads) {
    for (const row of threadRows(thread)) {
      const n = Number(row.likes);
      if (Number.isFinite(n) && n > 0) likes.push(n);
    }
  }
  if (!likes.length) return 10;
  likes.sort((a, b) => b - a);
  const topQuartile = likes[Math.min(likes.length - 1, Math.max(0, Math.floor(likes.length * 0.2)))];
  return Math.max(5, topQuartile);
}

export function filterThreadsByLens(threads = [], mode = 'all', { note = null, latestAddedIds = [] } = {}) {
  const addedSet = new Set(latestAddedIds || []);
  const highLikeThreshold = computeHighLikeThreshold(threads);

  const predicate = (thread) => {
    const rows = threadRows(thread);
    switch (mode) {
      case 'high_likes':
        return maxThreadLikes(thread) >= highLikeThreshold;
      case 'questions':
        return rows.some(isQuestionComment);
      case 'author_replies':
        return rows.some((row) => isAuthorComment(row, note));
      case 'with_images':
        return rows.some(hasCommentImage);
      case 'with_gaps':
        return (thread.coverage?.missing || 0) > 0;
      case 'latest_added':
        return addedSet.size > 0 && rows.some((row) => addedSet.has(row.commentId));
      case 'all':
      default:
        return true;
    }
  };

  const matched = threads.filter(predicate);
  if (mode === 'high_likes') {
    return [...matched].sort((a, b) => maxThreadLikes(b) - maxThreadLikes(a));
  }
  return matched;
}

export function countLensMatches(threads = [], context = {}) {
  const counts = {};
  for (const lens of COMMENT_LENS_MODES) {
    counts[lens.id] = filterThreadsByLens(threads, lens.id, context).length;
  }
  return counts;
}
