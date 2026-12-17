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

test('Top N uses all loaded likes and retains its denominator when only one row is picked', async () => {
  const { selectXhsBatchCards, xhsRankLabel } = await import('../src/platforms/xhs/batchShared.js');
  const rows = [12, null, 3, 1, 1, 11, 8, 5, 0].map((likes,i) => ({ noteId:String(i), likes }));
  const ranked = selectXhsBatchCards(rows,5,true);
  assert.deepEqual(ranked.map(r=>r.likes), [12,3,11,8,5]);
  assert.deepEqual(ranked.map(r=>r.__topRank), [1,5,2,3,4]);
  assert.equal(ranked[2].candidateCount, 9);
  assert.equal(xhsRankLabel(ranked[2]), '点赞第 2/8');
  assert.deepEqual(selectXhsBatchCards(rows, 2, false), rows.slice(0,2));
  assert.equal(selectXhsBatchCards(rows, 9, true).at(-1).__likesParsed, 0);
});

test('a visible slider has a single event id shared by manual and dispatched reads', async () => {
  const { stopForXhsSlider } = await import('../src/platforms/xhs/sliderObservation.js');
  const { observeXhsDetailRiskFromDocument } = await import('../src/linggan/accountEligibilityProbe.js');
  let visible = false;
  const doc = {querySelector:()=>({ getBoundingClientRect:()=>({width:80,height:30}), checkVisibility:()=>visible }),
    querySelectorAll:()=>[{innerText:'安全验证 拖动箭头完成拼图'}]};
  const sent = [];
  const send = event => sent.push(event);
  assert.equal(stopForXhsSlider(doc,send),false);
  assert.equal(observeXhsDetailRiskFromDocument(doc),null);
  visible=true;
  const report=observeXhsDetailRiskFromDocument(doc);
  for(let i=0;i<5;i++) assert.equal(stopForXhsSlider(doc,send),true);
  await Promise.resolve();
  assert.equal(sent.length,1);
  assert.equal(report.riskSignalId,sent[0].riskSignalId);
  assert.deepEqual(Object.keys(sent[0]).sort(),['action','riskSignalId']);
  visible=false;
  assert.equal(stopForXhsSlider(doc,send),false);
  visible=true;
  assert.equal(stopForXhsSlider(doc,send),true);
  await Promise.resolve();
  assert.equal(sent.length,2);
  assert.notEqual(sent[0].riskSignalId,sent[1].riskSignalId);
});

test('verification stops both XHS batches without a success event, empty result or navigation', async t => {
  const { BatchNoteController, BatchCommentController } = await import('../src/platforms/xhs/batchController.js');
  const saved = { window:globalThis.window, document:globalThis.document };
  t.after(()=>Object.assign(globalThis,saved));
  globalThis.window = {location:new URL('https://www.xiaohongshu.com/search_result')};
  globalThis.document = { body:{innerText:'安全验证 拖动箭头完成拼图'}, querySelectorAll:()=>[] };
  for (const Controller of [BatchNoteController,BatchCommentController]) {
    const ctrl = new Controller();
    const events=[];
    Object.assign(ctrl,{isRunning:true,noteList:[{noteId:'one'},{noteId:'two'}],onStateChange:p=>events.push(p),
      _closeNotePopup:assert.fail,_captureOneNote:assert.fail,_captureNoteWithTimeout:assert.fail});
    let terminal;
    ctrl._finalizeCollectionRun = async (status,patch)=>{terminal={status,...patch}};
    if(ctrl.type==='batchNotes') await ctrl._captureLoop();
    else await ctrl._collectLoop();
    assert.equal(terminal.status,'stopped');
    assert.equal(terminal.stopReason,'risk_control');
    assert.equal(terminal.itemsFailed,0);
    assert.equal(terminal.itemsUnfinished,2);
    assert.equal(events.at(-1).taskState,'idle');
    assert.match(events.at(-1).message,/验证.*已停止/);
    assert.equal(events.some(p=>p.status==='done'||/成功 0|共采集 0/.test(p.message)),false);
  }
});
