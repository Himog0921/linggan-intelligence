import {
  buildSelectorCheck,
  finalizeSelectorPreflight,
  publishSelectorHealthSnapshot,
} from '../../shared/selectorHealth.js';
import { POPUP_SELECTORS } from './batchShared.js';
import { PAGE_TYPE } from '../../shared/constants.js';
import { readXhsSsrNoteDetailMap } from './ssrNoteMap.js';

const PROFILE_FEED_SELECTOR = '#userPostedFeeds';
const PROFILE_ALT_FEED_SELECTORS = ['#userCollectedFeeds', '#userLikedFeeds'];
const FEEDS_CONTAINER_SELECTOR = '.feeds-container';
const SELECTOR_VERIFIED_AT = '2026-04-28T00:00:00+08:00';
const SEARCH_FEED_VERIFIED_AT = '2026-06-01T00:00:00+08:00';
const NOTE_DETAIL_SIGNAL_SELECTORS = POPUP_SELECTORS;
const COMMENTS_CONTAINER_SELECTORS = [
  '.comments-el',
  '.comments-container',
  '[class*="comment-list"]',
  '[class*="comment_container"]',
  '.parent-comment',
  '.comment-item',
];
const AUTHOR_PAGE_SELECTORS = [
  '.user-name',
  '.user-redId',
  '.user-desc',
  '.user-image',
];

export function runXhsSelectorPreflight(
  action,
  { params = {}, document = window.document, win = window } = {},
) {
  const actionName = String(action || '').trim();

  switch (actionName) {
    case 'batchNotes':
      return runBatchPreflight('batchNotes', '批量笔记', params, document, win);
    case 'batchComments':
      return runBatchPreflight('batchComments', '批量评论', params, document, win);
    case 'collectCommentImages':
      return runCommentContainerPreflight(actionName, '评论图片区', document, win);
    case 'collectAuthor':
      return runAuthorPreflight(document, win);
    default:
      return publishSelectorHealthSnapshot(
        finalizeSelectorPreflight('xhs', actionName, {
          ok: true,
          code: 'ok',
          checks: [],
        }),
        win,
      );
  }
}

export function runXhsSelectorBootstrapProbe({ document = window.document, win = window } = {}) {
  const pageType = detectLocalXhsPageType(win);

  switch (pageType) {
    case PAGE_TYPE.SEARCH: {
      const check = buildPresenceCheck(
        document,
        'feed_container',
        [FEEDS_CONTAINER_SELECTOR],
        '笔记流容器',
        SEARCH_FEED_VERIFIED_AT,
      );
      return publishBootstrapDiagnostic(check, win, '当前搜索页暂未识别到笔记流容器', pageType);
    }
    case PAGE_TYPE.PROFILE: {
      const check = buildPresenceCheck(
        document,
        'author_profile_shell',
        AUTHOR_PAGE_SELECTORS,
        '博主页结构信号',
      );
      return publishBootstrapDiagnostic(check, win, '当前博主页暂未识别到基础资料区', pageType);
    }
    case PAGE_TYPE.NOTE_DETAIL: {
      const shellCheck = buildPresenceCheck(
        document,
        'note_detail_shell',
        NOTE_DETAIL_SIGNAL_SELECTORS,
        '笔记详情容器',
      );
      const ssrNoteMap = readXhsSsrNoteDetailMap(document);
      const ssrCheck = {
        name: 'note_detail_ssr_state',
        ok: Object.keys(ssrNoteMap).length > 0,
        selector: 'document.scripts -> window.__INITIAL_STATE__.note.noteDetailMap',
        detail: '笔记详情 SSR 状态',
        verifiedAt: new Date().toISOString(),
        stale: false,
      };
      const check = shellCheck.ok ? shellCheck : ssrCheck;
      return publishBootstrapDiagnostic(check, win, '当前笔记页暂未识别到详情容器信号', pageType);
    }
    default:
      return publishSelectorHealthSnapshot(
        finalizeSelectorPreflight('xhs', 'bootstrap', {
          // 这一类页面上没有要看的容器，但仍要如实说这次是在哪类页面上：
          // 「未识别到的页面」与「看过了、没事」不是一回事。
          pageType,
          ok: true,
          code: 'skipped',
          checks: [],
        }),
        win,
      );
  }
}

/**
 * Bootstrap only records what the page looked like at one moment. It does not authorize, start,
 * or reject collection, so a still-hydrating SPA must not be labelled as a blocked selector.
 * Action-specific preflight continues to use `ok: false` immediately before the action it can
 * actually stop.
 */
function publishBootstrapDiagnostic(check, win, unavailableMessage, pageType = '') {
  const ready = check.ok === true;
  const result = finalizeSelectorPreflight('xhs', 'bootstrap', {
    // 探针走到哪一类页面是在这里探测出来的，因此由这里说，不从检查项名字里反推。
    pageType,
    ok: true,
    code: ready ? 'ok' : 'not_ready',
    message: ready ? '' : unavailableMessage,
    checks: [check],
  });
  return publishSelectorHealthSnapshot({
    ...result,
    kind: 'diagnostic',
    diagnosticState: ready ? 'ready' : 'not_ready',
  }, win);
}

function runBatchPreflight(action, label, params, document, win) {
  const mode = String(params?.mode || '').trim().toLowerCase();
  const isProfileMode = mode === 'profile';
  // 要哪一类容器由 mode 决定，但**这次检查发生在哪一类页面**是页面自己说了算：
  // 任务说了博主页而人停在搜索页，正是诊断要如实说出来的那件事。
  const pageType = detectLocalXhsPageType(win);
  const href = String(win?.location?.href || '').trim();
  const isBoardOrCollectionTab = /\/board\/[a-z0-9]+/i.test(href) || /[?&]tab=(?:fav|collect|collected|liked|like|album)\b/i.test(href);
  const profileSelectors = isBoardOrCollectionTab
    ? [PROFILE_FEED_SELECTOR, ...PROFILE_ALT_FEED_SELECTORS, FEEDS_CONTAINER_SELECTOR]
    : [PROFILE_FEED_SELECTOR, ...PROFILE_ALT_FEED_SELECTORS];
  const check = buildPresenceCheck(
    document,
    isProfileMode ? 'profile_feed_container' : 'feed_container',
    isProfileMode ? profileSelectors : [FEEDS_CONTAINER_SELECTOR],
    isProfileMode ? '博主页笔记流容器' : '笔记流容器',
    isProfileMode ? SELECTOR_VERIFIED_AT : SEARCH_FEED_VERIFIED_AT,
  );

  return publishSelectorHealthSnapshot(
    finalizeSelectorPreflight('xhs', action, {
      pageType,
      ...(check.ok
        ? {
            ok: true,
            code: 'ok',
            checks: [check],
          }
        : {
            ok: false,
            code: 'selector_missing',
            message: `${label}页面结构已变化，未找到${check.detail}`,
            checks: [check],
          }),
    }),
    win,
  );
}

function runCommentContainerPreflight(action, label, document, win) {
  const pageType = detectLocalXhsPageType(win);
  const check = buildPresenceCheck(
    document,
    'comments_container',
    COMMENTS_CONTAINER_SELECTORS,
    '评论容器',
  );

  return publishSelectorHealthSnapshot(
    finalizeSelectorPreflight('xhs', action, {
      pageType,
      ...(check.ok
        ? {
            ok: true,
            code: 'ok',
            checks: [check],
          }
        : {
            ok: false,
            code: 'selector_missing',
            message: `${label}页面结构已变化，未找到${check.detail}`,
            checks: [check],
          }),
    }),
    win,
  );
}

function runAuthorPreflight(document, win) {
  const pageType = detectLocalXhsPageType(win);
  const check = buildPresenceCheck(
    document,
    'author_profile_shell',
    AUTHOR_PAGE_SELECTORS,
    '博主页结构信号',
  );

  return publishSelectorHealthSnapshot(
    finalizeSelectorPreflight('xhs', 'collectAuthor', {
      pageType,
      ...(check.ok
        ? {
            ok: true,
            code: 'ok',
            checks: [check],
          }
        : {
            ok: false,
            code: 'selector_missing',
            message: `博主页页面结构已变化，未找到${check.detail}`,
            checks: [check],
          }),
    }),
    win,
  );
}

function buildPresenceCheck(document, name, selectors, detail, verifiedAt = SELECTOR_VERIFIED_AT) {
  const selectorList = Array.isArray(selectors) ? selectors : [selectors];
  const matchedSelector = selectorList.find((selector) => hasSelector(document, selector)) || '';
  return buildSelectorCheck({
    name,
    ok: Boolean(matchedSelector),
    selector: matchedSelector || selectorList.join(' | '),
    detail,
    verifiedAt,
  });
}

function hasSelector(document, selector) {
  try {
    return Boolean(document?.querySelector?.(selector));
  } catch {
    return false;
  }
}

function detectLocalXhsPageType(win = globalThis.window) {
  const href = String(win?.location?.href || '').trim();
  const pathname = String(win?.location?.pathname || '').trim();

  if (/\/explore\/[a-z0-9]+/i.test(pathname) || /\/discovery\/item\/[a-z0-9]+/i.test(pathname)) {
    return PAGE_TYPE.NOTE_DETAIL;
  }
  if (/\/search_result/.test(pathname) || href.includes('keyword=')) {
    return PAGE_TYPE.SEARCH;
  }
  if (/\/user\/profile\/[a-z0-9]+/i.test(pathname) || /\/board\/[a-z0-9]+/i.test(pathname)) {
    return PAGE_TYPE.PROFILE;
  }
  if (pathname === '/' || pathname === '/explore') {
    return PAGE_TYPE.EXPLORE;
  }
  return PAGE_TYPE.UNKNOWN;
}
