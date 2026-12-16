// The desktop photo page also has a video element for its soundtrack.
// Only pictures inside the work's player belong in this record.
export function readDouyinNote(root, id, observedAt = Date.now()) {
  if (!root) return null;
  const outsideComments = element => !element.closest('[data-e2e="comment-list"], [data-e2e="comment-item"]');
  const author = [...root.querySelectorAll('a[href*="/user/"]')]
    .find(link => outsideComments(link) && link.innerText?.trim() && !link.href.includes('/user/self'));
  const authorId = author?.href.match(/\/user\/([\w-]+)/)?.[1];
  const title = root.querySelector('h3')?.innerText?.trim();
  if (!authorId || !title) return null;
  const player = root.querySelector('[data-e2e="player-container"]');
  const images = [...new Set([...(player?.querySelectorAll('img') || [])]
    .filter(img => img.naturalWidth > 150 && img.naturalHeight > 150)
    .map(img => img.currentSrc || img.src).filter(url => /^https:\/\//.test(url)))];
  const count = name => {
    const text = root.querySelector(`[data-e2e="${name}"]`)?.innerText?.trim().replaceAll(',', '');
    if (name === 'feed-comment-icon' && text === '抢首评') return 0;
    const value = text?.match(/^(\d+(?:\.\d+)?)(万|亿)?$/);
    if (!value) return null;
    return Math.round(Number(value[1]) * ({ 万: 10000, 亿: 100000000 }[value[2]] ?? 1));
  };
  const publishedAtText = root.innerText.match(/发布时间[：:]\s*(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d)/)?.[1];
  const publishedAt = publishedAtText ? Date.parse(publishedAtText.replace(' ', 'T') + '+08:00') : null;
  const url = `https://www.douyin.com/note/${id}`;
  return {
    noteId: 'dy_' + id, contentId: 'dy_' + id, platformContentId: id, platform: 'douyin',
    type: 'normal', url, canonicalUrl: url, title, content: title, bodyText: title,
    authorId, authorName: author.innerText.trim(), authorEntityId: 'dy_' + authorId,
    likes: count('video-player-digg'), comments: count('feed-comment-icon'),
    collects: count('video-player-collect'), shares: count('video-player-share'),
    images, imageCandidates: images.map(src => [src]), cover: images[0], coverImg: images[0],
    mediaDownloadStatus: images.length ? '待下载' : '未观察到图片',
    publishedAt, publishedAtText, publishedAtSourceKind: publishedAtText ? 'visible_text' : 'unknown',
    publishedAtSourceField: publishedAtText ? '发布时间' : undefined,
    publishedAtReferenceObservedAt: new Date(observedAt).toISOString(),
    dataSource: 'douyin_note_detail_dom', sourceTier: 'dom', syncStatus: 'local',
    collectedAt: observedAt, updatedAt: observedAt, createdAt: observedAt,
  };
}
