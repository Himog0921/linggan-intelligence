import { mapDouyinCommentRecord } from './commentApi.js';
import { commentDisplayTime } from '../../shared/commentEvidence.js';
import { parseCount } from '../../shared/utils.js';

const ITEM = '[data-e2e="comment-item"]';

const LIST = '[data-e2e="comment-list"]';

export function visibleCommentLists(root) {
  return [...root.querySelectorAll(LIST)].filter(list => list.getClientRects().length);
}

export function hasVisibleCommentListEnd(root) {
  const lists = visibleCommentLists(root);
  return lists.length === 1 && [...lists[0].children].some(node =>
    !node.matches(ITEM) && node.getClientRects().length && node.innerText.trim() === '暂时没有更多评论');
}

// The recommendations tab leaves a hidden comment list in the document.
// Use the paired tabs in the detail sidebar, never the comment editor or a count elsewhere.
export function openCommentTab(root) {
  if (visibleCommentLists(root).length) return false;
  const tab = [...root.querySelectorAll('#detailrelatedVideoCard div')].find(el =>
    el.getClientRects().length && el.previousElementSibling?.innerText.trim() === '相关推荐'
    && /^评论\s*[（(]\s*\d+\s*[）)]$/.test(el.innerText.trim()));
  const entry = tab || (root.getAttribute?.('data-e2e') === 'feed-active-video'
    && root.querySelector('[data-e2e="feed-comment-icon"]'));
  if (!entry || !entry.getClientRects().length) return false;
  entry.click();
  return true;
}

// A blank list while switching tabs is not evidence of zero comments.
export function confirmsEmptyComments(root) {
  const lists = visibleCommentLists(root);
  if (lists.length !== 1 || lists[0].innerText.trim() !== '暂无评论' || lists[0].querySelector(ITEM)) return false;
  if (root.getAttribute?.('data-e2e') === 'feed-active-video') {
    return /^(0|抢首评)$/.test(root.querySelector('[data-e2e="feed-comment-icon"]')?.innerText.trim());
  }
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

function visibleText(body) {
  // innerText omits emoji-only replies. Substitute the label on a detached copy.
  if (!body.querySelector?.('img[alt], .semi-tag')) return body.innerText.trim();
  const copy = body.cloneNode(true);
  for (const tag of copy.querySelectorAll('.semi-tag')) tag.remove();
  for (const img of copy.querySelectorAll('img')) {
    img.replaceWith(/^\[[^\]]+\]$/.test(img.alt) ? img.alt : '');
  }
  for (const br of copy.querySelectorAll('br')) br.replaceWith('\n');
  return copy.textContent.trim();
}

function readMeta(body) {
  const value = body.nextElementSibling?.innerText?.trim() || '';
  const [label, region = ''] = value.split(/\s*[·•]\s*|\n/, 2);
  const time = commentDisplayTime(label);
  return { time, region: time ? region.trim() : '' };
}

// Expanded replies may mount before their only image has decoded. Wait for
// the current window, without starting another request or scrolling other roots.
export async function waitForCommentPictures(container, { maxTotal, active, waitIfPaused, known }) {
  const items = container.matches(ITEM)
    ? [container, ...container.querySelectorAll(ITEM)] : [...container.querySelectorAll(ITEM)];
  const pending = known ? items.filter(item => !known.has(itemId(item))) : items;
  const bodies = pending.slice(0, maxTotal || items.length).map(item =>
    item.querySelector('[data-e2e="video-comment-more"]')?.parentElement?.nextElementSibling
  ).filter(Boolean);
  const loading = body => {
    if (!body.isConnected) return false;
    const photos = [...body.querySelectorAll('img')].filter(img => !/^\[[^\]]+\]$/.test(img.alt));
    return photos.some(img => !img.complete || !img.currentSrc && !img.src)
      || (!photos.length && !body.textContent.trim() && !body.querySelector('img[alt]'));
  };
  for (let i = 0; i < 20 && bodies.some(loading); i++) {
    await waitIfPaused();
    if (!active()) return;
    await new Promise(resolve => setTimeout(resolve, 120));
  }
}

// A detail page nests replies inside their parent. Read only the current
// comment body, excluding avatars, the action area and nested replies.
export function readVisibleComments(list, note, { maxTotal, maxSubComments, collectionRunId, thread, known }) {
  const rows = [];
  const seen = new Map();
  const replyCounts = new Map();
  const items = thread ? [thread, ...thread.querySelectorAll(ITEM)] : list.querySelectorAll(ITEM);
  for (const item of items) {
    if (maxTotal && rows.length >= maxTotal) break;
    if (!item.getClientRects().length) continue;
    const cid = itemId(item);
    if (!cid || seen.has(cid)) continue;
    const parent = item.parentElement.closest(ITEM);
    const parentId = parent ? itemId(parent) : '';
    if (parent && !seen.has(parentId)) continue;
    const replies = replyCounts.get(parentId) || 0;
    if (parent && maxSubComments && replies >= maxSubComments) continue;
    const header = item.querySelector('[data-e2e="video-comment-more"]').parentElement;
    const author = [...(item.querySelectorAll?.('a[href*="/user/"]') || [])]
      .find(link => link.closest(ITEM) === item && link.innerText.trim())
      || item.querySelector('a[href*="/user/"]');
    if (!author || author.closest(ITEM) !== item) continue;
    const nickname = visibleText(author);
    const body = header.nextElementSibling;
    if (!body || body.closest(ITEM) !== item) continue;
    const text = visibleText(body);
    const images = [...body.querySelectorAll('img')].filter(img =>
      img.closest(ITEM) === item && img.width > 48 && img.naturalWidth > 80
    ).map(img => img.currentSrc || img.src).filter(url => url.startsWith('https://'));
    if (!text && !images.length) continue;
    const { time, region } = readMeta(body);
    const raw = {
      cid, text, ip_label: region, displayedTime: time, user: { nickname, sec_uid: author.pathname.split('/user/')[1] },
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
      rawSource: 'douyin.comment_dom', images, commentImageUrls: images,
      time, publishedAtText: time, authorName: nickname,
    });
    if (!parent) {
      const remaining = replyButton(item)?.innerText.match(/^展开\s*(\d+)\s*条回复$/)?.[1];
      if (remaining && !item.querySelector(ITEM)) record.reportedReplyCount = Number(remaining);
    }
    seen.set(cid, record);
    if (parent) replyCounts.set(parentId, replies + 1);
    if (!known?.has(cid)) rows.push({ record, raw });
  }
  return rows;
}

function replyButton(root) {
  return [...(root.querySelectorAll?.('button') || [])].find(button => {
    if (button.closest(ITEM) !== root || !button.getClientRects().length || button.disabled) return false;
    const label = button.innerText.trim();
    if (/^展开\s*\d+\s*条回复$/.test(label)) return true;
    return label === '展开更多' && button.nextElementSibling?.innerText.trim() === '收起';
  });
}

// Only explicit manual “展开更多回复” runs use the page's own controls.
// Reaching the bottom of a rendered list alone does not establish full coverage.
export async function walkVisibleComments(list, note, {
  maxTotal, collectionRunId, active, waitIfPaused, append, flush, selectedRoots, known, scope = document,
}) {
  const visited = new Set();
  let count = 0;
  const canRead = () => active() && list.isConnected && visibleCommentLists(scope).length === 1
    && list.getClientRects().length > 0;
  async function waitForGrowth(node, before) {
    for (let attempt = 0; attempt < 15; attempt++) {
      await new Promise(resolve => setTimeout(resolve, 200));
      await waitIfPaused();
      if (!canRead()) return false;
      if (node.querySelectorAll(ITEM).length > before) return true;
    }
    return false;
  }

  while (canRead()) {
    const roots = [...list.querySelectorAll(ITEM)].filter(item => !item.parentElement.closest(ITEM));
    for (const root of roots) {
      const id = itemId(root);
      if (!id || (selectedRoots && !selectedRoots.has(id)) || visited.has(id) || !root.getClientRects().length) continue;
      await waitIfPaused();
      if (!canRead()) return;
      visited.add(id);
      let button = replyButton(root);
      const declared = !root.querySelector(ITEM) && button?.innerText.match(/\d+/)?.[0];
      const newReplies = () => {
        const replies = root.querySelectorAll(ITEM);
        return known ? [...replies].filter(item => !known.has(itemId(item))).length : replies.length;
      };
      while (button && (!maxTotal || count + 1 + newReplies() < maxTotal)) {
        const before = root.querySelectorAll(ITEM).length;
        button.scrollIntoView({ block: 'nearest' });
        await new Promise(resolve => setTimeout(resolve, 450));
        await waitIfPaused();
        if (!canRead()) return;
        if (!button.isConnected || replyButton(root) !== button) break;
        // Douyin places the action on the label wrapper inside the button.
        const label = [...button.querySelectorAll('span')].find(span =>
          span.innerText.trim() === button.innerText.trim() && span.getClientRects().length);
        (label || button).click();
        if (!await waitForGrowth(root, before)) break;
        button = replyButton(root);
      }
      await waitForCommentPictures(root, {
        maxTotal: maxTotal ? maxTotal - count : 0, active: canRead, waitIfPaused, known,
      });
      await waitIfPaused();
      if (!canRead()) return;
      const rows = readVisibleComments(list, note, {
        thread: root, known, collectionRunId, maxTotal: maxTotal ? maxTotal - count : 0,
      });
      if (declared && rows.length) rows[0].record.reportedReplyCount = Number(declared);
      count = append(rows);
      if (maxTotal && count >= maxTotal) return;
    }
    await flush();
    if (selectedRoots) return;
    await waitIfPaused();
    if (!canRead()) return;
    const items = list.querySelectorAll(ITEM);
    if ([...items].filter(row => !row.parentElement.closest(ITEM)).length > roots.length) continue;
    const footer = list.lastElementChild;
    if (!footer || !/^加载中[.…]*$/.test(footer.innerText.trim())) return;
    footer.scrollIntoView({ block: 'center' });
    if (!await waitForGrowth(list, items.length)) return;
  }
}
