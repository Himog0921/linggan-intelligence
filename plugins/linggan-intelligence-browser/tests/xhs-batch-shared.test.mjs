import test from 'node:test';
import assert from 'node:assert/strict';

import { getActiveCommentsContext } from '../src/platforms/xhs/batchShared.js';

function createFakeEnv() {
  const defaultView = {
    getComputedStyle(el) {
      return el.__style || {
        display: 'block',
        visibility: 'visible',
        opacity: '1',
      };
    },
  };

  const document = {
    defaultView,
    querySelectorAll(selector) {
      return this.__queries?.[selector] || [];
    },
    __queries: {},
  };

  function createElement({
    width = 200,
    height = 200,
    style = null,
    text = '',
    queries = {},
    parent = null,
  } = {}) {
    const el = {
      ownerDocument: document,
      offsetWidth: width,
      offsetHeight: height,
      parentElement: parent,
      innerText: text,
      __style: style,
      __queries: queries,
      getBoundingClientRect() {
        return { width, height };
      },
      querySelectorAll(selector) {
        return this.__queries?.[selector] || [];
      },
    };
    return el;
  }

  return { document, createElement };
}

test('getActiveCommentsContext prefers visible comments container inside active detail root', () => {
  const { document, createElement } = createFakeEnv();

  const hiddenContainer = createElement({
    width: 0,
    height: 0,
    style: { display: 'none', visibility: 'hidden', opacity: '0' },
    text: '共 99 条评论',
  });
  const activeCommentItem = createElement({ width: 20, height: 20 });
  const activeContainer = createElement({
    text: '共 3 条评论',
    queries: {
      '.parent-comment, .comment-item': [activeCommentItem],
    },
  });
  const detailRoot = createElement({
    width: 320,
    height: 640,
    queries: {
      '.comments-container': [activeContainer],
      '[class*="comments"]': [activeContainer],
    },
  });
  activeContainer.parentElement = detailRoot;

  document.__queries = {
    '.note-detail': [detailRoot],
    '.comments-container': [hiddenContainer, activeContainer],
    '[class*="comments"]': [hiddenContainer, activeContainer],
  };

  const result = getActiveCommentsContext(document);

  assert.equal(result.root, detailRoot);
  assert.equal(result.container, activeContainer);
  assert.equal(result.hasCommentItems, true);
  assert.equal(result.hasCommentMeta, true);
});

test('getActiveCommentsContext detects explicit empty comments state', () => {
  const { document, createElement } = createFakeEnv();

  const emptyContainer = createElement({
    text: '还没有评论，快来抢沙发',
  });
  const detailRoot = createElement({
    width: 320,
    height: 640,
    queries: {
      '.comments-container': [emptyContainer],
      '[class*="comments"]': [emptyContainer],
    },
  });
  emptyContainer.parentElement = detailRoot;

  document.__queries = {
    '.note-detail': [detailRoot],
    '.comments-container': [emptyContainer],
    '[class*="comments"]': [emptyContainer],
  };

  const result = getActiveCommentsContext(document);

  assert.equal(result.container, emptyContainer);
  assert.equal(result.hasCommentItems, false);
  assert.equal(result.hasExplicitEmptyState, true);
});

test('visible empty discussion is distinct from a footer, loading text and real comments', () => {
  const { document, createElement } = createFakeEnv();
  const current = createElement({text:'这是一片荒地\n点击评论'});
  current.matches = selector => selector === '.comments-el .no-comments';
  document.__queries = { '[class*="comments"]':[current] };
  const read = () => getActiveCommentsContext(document).hasExplicitEmptyState;
  assert.equal(read(), true);
  current.__queries['.parent-comment, .comment-item'] = [createElement()];
  assert.equal(read(), false);
  current.__queries = {};
  current.matches = () => false;
  assert.equal(read(), false);
  for (const text of ['评论','加载中','共 3 条评论\n暂无评论','我的帖子还没有评论']) {
    current.innerText = text;
    assert.equal(read(), false, text);
  }
  current.innerText = '共 0 条评论';
  assert.equal(read(), true);
});
