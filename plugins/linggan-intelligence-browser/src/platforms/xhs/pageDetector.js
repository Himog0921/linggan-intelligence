import { PAGE_TYPE } from '../../shared/constants.js';

function isVisibleContainer(el) {
  if (!el) return false;
  if (el.hidden) return false;
  if (typeof el.getBoundingClientRect === 'function') {
    const rect = el.getBoundingClientRect();
    if (rect.width === 0 && rect.height === 0) return false;
  }
  return true;
}

/**
 * 识别小红书个人主页 / 专辑页当前激活的子视图（作品 / 收藏 / 点赞 / 专辑）
 */
export function detectXhsProfileSubSurface(doc = globalThis.document, url = globalThis.window?.location?.href || '') {
  try {
    const parsed = new URL(String(url || ''), 'https://www.xiaohongshu.com');
    const pathname = parsed.pathname || '';
    if (/\/board\/[a-z0-9]+/i.test(pathname)) return 'board';
    const tabParam = String(parsed.searchParams.get('tab') || '').trim().toLowerCase();
    if (['fav', 'collect', 'collected', 'album'].includes(tabParam)) return 'collected';
    if (['liked', 'like'].includes(tabParam)) return 'liked';
  } catch {
    if (/\/board\/[a-z0-9]+/i.test(String(url || ''))) return 'board';
  }

  if (doc && typeof doc.querySelector === 'function') {
    const collectedEl = doc.querySelector('#userCollectedFeeds');
    if (collectedEl && isVisibleContainer(collectedEl)) return 'collected';
    const likedEl = doc.querySelector('#userLikedFeeds');
    if (likedEl && isVisibleContainer(likedEl)) return 'liked';
    const activeTab = doc.querySelector('.reds-tab-item.active, .sub-tab-list .active, [class*="tab-item"][class*="active"]');
    const activeText = String(activeTab?.textContent || '').trim();
    if (/收藏|专辑/.test(activeText)) return 'collected';
    if (/赞过|点赞/.test(activeText)) return 'liked';
  }

  return 'posted';
}

/**
 * 解析当前小红书个人主页/收藏/点赞/专辑对应的可见笔记流容器选择器
 */
export function resolveXhsProfileFeedSelector(doc = globalThis.document, url = globalThis.window?.location?.href || '') {
  const subSurface = detectXhsProfileSubSurface(doc, url);
  if (subSurface === 'board') return '.feeds-container';
  if (subSurface === 'collected') {
    if (doc?.querySelector?.('#userCollectedFeeds')) return '#userCollectedFeeds';
    return '.feeds-container:not(#userPostedFeeds)';
  }
  if (subSurface === 'liked') {
    if (doc?.querySelector?.('#userLikedFeeds')) return '#userLikedFeeds';
    return '.feeds-container:not(#userPostedFeeds)';
  }
  return '#userPostedFeeds';
}

/**
 * 检测当前页面类型（小红书）
 * 根据 URL 和 DOM 特征判断
 */
export function detectPageType() {
  const url = window.location.href;
  const pathname = window.location.pathname;

  // 笔记详情页：/explore/xxx 或 /discovery/item/xxx
  if (/\/explore\/[a-z0-9]+/i.test(pathname) ||
      /\/discovery\/item\/[a-z0-9]+/i.test(pathname)) {
    return { type: PAGE_TYPE.NOTE_DETAIL, url };
  }

  // 小红书签名分享有时会走 /user/profile/{authorId}/{noteId}?xsec_token=...
  // 这类页面虽然路径像博主主页，实际打开的是单篇作品详情。
  if (/\/user\/profile\/[a-z0-9]+\/[a-z0-9]+/i.test(pathname) && /xsec_token=/i.test(url)) {
    return { type: PAGE_TYPE.NOTE_DETAIL, url };
  }

  // 搜索结果页
  if (/\/search_result/.test(pathname) || url.includes('keyword=')) {
    return { type: PAGE_TYPE.SEARCH, url };
  }

  // 专辑详情页：/board/xxx（复用个人主页批量与挑选能力）
  if (/\/board\/[a-z0-9]+/i.test(pathname)) {
    return { type: PAGE_TYPE.PROFILE, subSurface: 'board', url };
  }

  // 博主主页（含个人发布 / 收藏 / 点赞 Tab）：/user/profile/xxx
  if (/\/user\/profile\/[a-z0-9]+/i.test(pathname)) {
    return { type: PAGE_TYPE.PROFILE, url };
  }

  // 发现页
  if (pathname === '/' || pathname === '/explore') {
    return { type: PAGE_TYPE.EXPLORE, url };
  }

  return { type: PAGE_TYPE.UNKNOWN, url };
}
