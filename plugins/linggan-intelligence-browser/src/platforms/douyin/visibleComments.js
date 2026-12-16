import { mapDouyinCommentRecord } from './commentApi.js';
import { parseCount } from '../../shared/utils.js';

const ITEM = '[data-e2e="comment-item"]';

const LIST = '[data-e2e="comment-list"]';

export function visibleCommentLists(root) {
  return [...root.querySelectorAll(LIST)].filter(list => list.getClientRects().length);
}

// The recommendations tab leaves a hidden comment list in the document.
// Use the paired tabs in the detail sidebar, never the comment editor or a count elsewhere.
export function openCommentTab(root) {
  if (visibleCommentLists(root).length) return false;
  const tab = [...root.querySelectorAll('#detailrelatedVideoCard div')].find(el =>
    el.getClientRects().length && el.previousElementSibling?.innerText.trim() === '相关推荐'
    && /^评论\s*[（(]\s*\d+\s*[）)]$/.test(el.innerText.trim()));
  if (!tab) return false;
  tab.click();
  return true;
}

// A blank list while switching tabs is not evidence of zero comments.
export function confirmsEmptyComments(root) {
  const lists = visibleCommentLists(root);
  if (lists.length !== 1 || lists[0].innerText.trim() !== '暂无评论' || lists[0].querySelector(ITEM)) return false;
  const sidebar = lists[0].closest('#detailrelatedVideoCard');
  return Boolean(sidebar && [...sidebar.querySelectorAll('div')].some(el =>
    el.getClientRects().length && el.previousElementSibling?.innerText.trim() === '相关推荐'
    && /^评论\s*[（(]\s*0\s*[）)]$/.test(el.innerText.trim())));
}

function itemId(item) {
  const marker = item.querySelector('[data-e2e="video-comment-more"] [id^="tooltip_"]');
  if (marker?.closest(ITEM) !== item) return '';
  return marker.id.match(/^tooltip_(\d+)$/)?.[1] || '';
}

// A detail page nests replies inside their parent. Read only the current
// comment body, excluding avatars, the action area and nested replies.
export function readVisibleComments(list, note, { maxTotal, maxSubComments, collectionRunId }) {
  const rows = [];
  const seen = new Map();
  const replyCounts = new Map();
  for (const item of list.querySelectorAll(ITEM)) {
    if (maxTotal && rows.length >= maxTotal) break;
    if (!item.getClientRects().length) continue;
    const cid = itemId(item);
    if (!cid || seen.has(cid)) continue;
    const parent = item.parentElement.closest(ITEM);
    const parentId = parent ? itemId(parent) : '';
    if (parent && !seen.has(parentId)) continue;
    const replies = replyCounts.get(parentId) || 0;
    if (parent && maxSubComments && replies >= maxSubComments) continue;
    const author = item.querySelector('a[href*="/user/"]');
    if (!author || author.closest(ITEM) !== item) continue;
    const header = item.querySelector('[data-e2e="video-comment-more"]').parentElement;
    const body = header.nextElementSibling;
    if (!body || body.closest(ITEM) !== item) continue;
    const text = body.innerText.trim();
    const images = [...body.querySelectorAll('img')].filter(img =>
      img.closest(ITEM) === item && img.width > 48 && img.naturalWidth > 80
    ).map(img => img.currentSrc || img.src).filter(url => url.startsWith('https://'));
    if (!text && !images.length) continue;
    const raw = {
      cid, text, user: { nickname: author.innerText.trim(), sec_uid: author.pathname.split('/user/')[1] },
      image_list: images.map(url => ({ origin_url: { url_list: [url] } })),
    };
    const record = mapDouyinCommentRecord(raw, note, {
      parseCount, parentCommentId: parentId, rootCommentId: seen.get(parentId)?.rootCommentId,
      level: parent ? seen.get(parentId).level + 1 : 1, sortMode: 'visible',
      positionIndex: rows.length + 1, collectionRunId,
    });
    const likeText = body.parentElement.querySelector('p')?.innerText.trim();
    Object.assign(record, {
      likes: /^\d+(?:\.\d+)?[万亿]?$/.test(likeText) ? parseCount(likeText) : null,
      dataQuality: 'degraded', sourceTier: 'dom', qualityReason: 'visible_comments_only',
      rawSource: 'douyin.comment_dom', images,
    });
    seen.set(cid, record);
    if (parent) replyCounts.set(parentId, replies + 1);
    rows.push({ record, raw });
  }
  return rows;
}
