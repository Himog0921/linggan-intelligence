// Search and profile overlays keep the previous and next players mounted.
export function activeModal(id, root = document) {
  const players = root.querySelectorAll('[data-e2e="feed-active-video"][data-e2e-vid]');
  if (players.length !== 1 || players[0].getAttribute('data-e2e-vid') !== id) return null;
  return players[0];
}

export function modalIsPhoto(root) {
  return Boolean(root.querySelector('.dySwiperSlide') ||
    root.querySelector('[data-e2e="video-info"]')?.innerText?.split('\n').some(line => line.trim() === '图文'));
}

// A mounted title and image can precede the author link and decoded pixels.
// Stay on the same document and retain the existing six plus three second budget.
export async function waitForDouyinNote({ isCurrent, read, imageReady = note => note.images.length > 0, now = Date.now,
  pause = () => new Promise(resolve => setTimeout(resolve, 150)) }) {
  const deadline = now() + 6000;
  let imageDeadline;
  while (isCurrent()) {
    const note = read();
    if (note) imageDeadline ??= now() + 3000;
    if ((note && imageReady(note)) || now() >= (imageDeadline ?? deadline)) return note;
    await pause();
  }
  return null;
}

// Mounted photo controls replace a zero counter with these specific labels.
const PHOTO_ZERO_LABEL = {
  'video-player-digg': '赞',
  'feed-comment-icon': '抢首评',
  'video-player-collect': '收藏',
};

// The desktop photo page also has a video element for its soundtrack.
// Only pictures inside the work's player belong in this record.
export function readDouyinNote(root, id, observedAt = Date.now()) {
  if (!root) return null;
  const modal = root.getAttribute?.('data-e2e') === 'feed-active-video';
  const outsideComments = element => !element.closest('[data-e2e="comment-list"], [data-e2e="comment-item"]');
  const author = [...root.querySelectorAll('a[href*="/user/"]')]
    .find(link => outsideComments(link) && (modal || link.innerText?.trim()) && !link.href.includes('/user/self'));
  const authorId = author?.href.match(/\/user\/([\w-]+)/)?.[1];
  const title = root.querySelector(modal ? '[data-e2e="video-desc"]' : 'h3')?.innerText?.trim();
  const authorName = modal ? root.querySelector('[data-e2e="feed-video-nickname"]')?.innerText?.trim().replace(/^@/, '') : author?.innerText.trim();
  if (!authorId || !title) return null;
  const player = root.querySelector('[data-e2e="player-container"]');
  const photos = modal
    ? [...root.querySelectorAll('.dySwiperSlide')].map(slide => slide.querySelector('img')).filter(Boolean)
    : [...(player?.querySelectorAll('img') || [])];
  const images = [...new Set(photos
    .filter(img => img.naturalWidth > 150 && img.naturalHeight > 150)
    .map(img => img.currentSrc || img.src).filter(url => /^https:\/\//.test(url)))];
  const count = name => {
    const control = root.querySelector(`[data-e2e="${name}"]`);
    const text = control?.innerText?.trim().replaceAll(',', '');
    // Only the visible counter itself supports this label-to-zero rule.
    if (text && text === PHOTO_ZERO_LABEL[name] && control.getClientRects().length > 0) return 0;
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
    authorId, authorName, authorEntityId: 'dy_' + authorId,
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

// A profile modal can open /video/ first and redirect to /note/ after the
// initial document has answered a probe. A photo soundtrack has no video frame.
export function douyinDetailReady(root, pathname, id) {
  if (pathname === '/note/' + id) {
    return !!readDouyinNote(root.querySelector('[data-e2e="note-detail"]'), id);
  }
  if (pathname !== '/video/' + id) return false;
  // Chrome can defer video decoding in the unfocused collection window.
  // Use the video-only heading and author, never a recommendation or the photo soundtrack.
  const detail = root.querySelector('[data-e2e="video-detail"]');
  if (detail?.querySelector('[data-e2e="detail-video-info"] h1')?.innerText?.trim()
      && [...detail.querySelectorAll('[data-e2e="user-info"] a[href*="/user/"]')]
        .some(link => link.innerText?.trim() && !link.href.includes('/user/self'))) return true;
  return [...root.querySelectorAll('[data-e2e="player-container"] video')].some(video =>
    video.videoWidth > 0 && video.videoHeight > 0 && video.getClientRects().length > 0);
}
