import 'fake-indexeddb/auto';
import { BatchNoteController } from '../src/platforms/xhs/batchController.js';
import { noteStore } from '../src/db/noteStore.js';
import { localExecutionStore } from '../src/linggan/localExecutionStore.js';
import test from 'node:test';
import assert from 'node:assert/strict';

import {
  createXhsPageController,
  formatXhsDetailDeliveryMessage,
} from '../src/content/xhsPageController.js';
import { prepareDiscoveryReview } from '../src/linggan/manualBatch.js';
import { TASK_STATE } from '../src/shared/constants.js';

function createControllerHarness(overrides = {}) {
  const taskBarStates = [];
  const pauseResumeStates = [];

  const controller = createXhsPageController({
    MSG: {},
    collectComments: async () => ({ total: 0, comments: [] }),
    collectCommentImages: async () => ({ total: 0, images: [] }),
    collectNote: async () => ({}),
    collectAuthor: async () => ({}),
    BatchNoteController: function BatchNoteController() {},
    BatchCommentController: function BatchCommentController() {},
    injectUI: () => {},
    toggleStopButton: () => {},
    togglePauseResumeButtons: (isPaused) => {
      pauseResumeStates.push(isPaused);
    },
    showToast: () => {},
    showCommentLimitDialog: async () => ({}),
    showMediaDownloadDialog: async () => false,
    showBatchSettingsDialog: async () => ({}),
    ensureTaskControlBar: () => {},
    updateTaskControlBar: (state) => {
      taskBarStates.push(state);
    },
    hideTaskControlBar: () => {},
    isContextValid: () => true,
    reportDone: () => {},
    extractNoteId: () => 'note_1',
    sendToBackground: async () => ({}),
    downloadNoteMediaFromRecord: async () => ({}),
    ...overrides,
  });

  return { controller, taskBarStates, pauseResumeStates };
}

test('xhs batch pause keeps the latest progress summary instead of resetting to zero', () => {
  const { controller, taskBarStates, pauseResumeStates } = createControllerHarness();
  const batchNoteCtrl = {
    isRunning: true,
    pauseCalled: 0,
    pause() {
      this.pauseCalled += 1;
    },
    resume() {},
  };

  controller.setBatchNoteCtrl(batchNoteCtrl);
  controller.syncTaskUI({
    taskType: 'batchNotes',
    taskState: TASK_STATE.RUNNING,
    current: 3,
    total: 10,
    message: '正在采集第 3/10 条',
  });

  const receipt = controller.pauseActiveTask();

  assert.deepEqual(receipt, { success: true, state: 'paused' });
  assert.equal(batchNoteCtrl.pauseCalled, 1);
  assert.deepEqual(pauseResumeStates, [true]);

  const paused = taskBarStates.at(-1);
  assert.equal(paused.taskState, TASK_STATE.PAUSED);
  assert.equal(paused.current, 3);
  assert.equal(paused.total, 10);
  assert.equal(paused.message, '已暂停');
});

test('xhs batch resume keeps the latest progress summary instead of resetting to zero', () => {
  const { controller, taskBarStates, pauseResumeStates } = createControllerHarness();
  const batchCommentCtrl = {
    isRunning: true,
    resumeCalled: 0,
    pause() {},
    resume() {
      this.resumeCalled += 1;
    },
  };

  controller.setBatchCommentCtrl(batchCommentCtrl);
  controller.syncTaskUI({
    taskType: 'batchComments',
    taskState: TASK_STATE.PAUSED,
    current: 5,
    total: 12,
    message: '已暂停',
  });

  const receipt = controller.resumeActiveTask();

  assert.deepEqual(receipt, { success: true, state: 'running' });
  assert.equal(batchCommentCtrl.resumeCalled, 1);
  assert.deepEqual(pauseResumeStates, [false]);

  const resumed = taskBarStates.at(-1);
  assert.equal(resumed.taskState, TASK_STATE.RUNNING);
  assert.equal(resumed.current, 5);
  assert.equal(resumed.total, 12);
  assert.equal(resumed.message, '继续采集');
});

test('xhs stop reports success only while an existing batch task is active', () => {
  const { controller } = createControllerHarness();
  const batchNoteCtrl = {
    isRunning: true,
    stopCalled: 0,
    pause() {},
    resume() {},
    stop() {
      this.stopCalled += 1;
    },
  };

  controller.setBatchNoteCtrl(batchNoteCtrl);
  assert.deepEqual(controller.stopActiveTask(), { success: true, state: 'stopped' });
  assert.equal(batchNoteCtrl.stopCalled, 1);
});

test('xhs control actions refuse absent tasks without changing visible progress', () => {
  const { controller, taskBarStates, pauseResumeStates } = createControllerHarness();

  assert.deepEqual(controller.pauseActiveTask(), { success: false, state: 'no_active_task' });
  assert.deepEqual(controller.resumeActiveTask(), { success: false, state: 'no_active_task' });
  assert.deepEqual(controller.stopActiveTask(), { success: false, state: 'no_active_task' });
  assert.deepEqual(taskBarStates, []);
  assert.deepEqual(pauseResumeStates, []);
});

test('Linggan detail collection reports every receipt lane and never opens the manual media window', async () => {
  const originalWindow = globalThis.window;
  const originalDocument = globalThis.document;
  const toasts = [];
  let mediaDialogCalls = 0;
  let mediaDownloadCalls = 0;
  globalThis.window = { location: { href: 'https://www.xiaohongshu.com/explore/note_1' } };
  globalThis.document = {};

  try {
    const controller = createXhsPageController({
      MSG: {},
      assertPluginAuthorized: async () => ({ authorized: true }),
      collectComments: async () => ({ total: 0, comments: [] }),
      collectCommentImages: async () => ({ total: 0, images: [] }),
      collectNote: async () => ({
        title: '不应出现在回执里的原始标题',
        images: ['https://example.com/one.jpg'],
        lingganDetailPackageDelivery: {
          state: 'pending',
          lanes: { content: 'acknowledged', mediaSlots: 'pending', comments: 'acknowledged' },
        },
      }),
      collectAuthor: async () => ({}),
      BatchNoteController: function BatchNoteController() {},
      BatchCommentController: function BatchCommentController() {},
      injectUI: () => {},
      toggleStopButton: () => {},
      togglePauseResumeButtons: () => {},
      showToast: (message, tone) => toasts.push({ message, tone }),
      showCommentLimitDialog: async () => ({}),
      showMediaDownloadDialog: async () => {
        mediaDialogCalls += 1;
        return { mediaTypes: ['images'], count: 1 };
      },
      showBatchSettingsDialog: async () => ({}),
      ensureTaskControlBar: () => {},
      updateTaskControlBar: () => {},
      hideTaskControlBar: () => {},
      isContextValid: () => true,
      reportDone: () => {},
      extractNoteId: () => 'note_1',
      sendToBackground: async () => ({}),
      downloadNoteMediaFromRecord: async () => {
        mediaDownloadCalls += 1;
        return { total: 1, success: 1, failed: 0 };
      },
    });
    const button = { dataset: { action: 'collectNote', params: '{}' } };
    await controller.handleButtonClick({
      target: { closest: (selector) => (selector === '.lgboom-btn' ? button : null) },
    });

    assert.equal(mediaDialogCalls, 0);
    assert.equal(mediaDownloadCalls, 0);
    assert.equal(toasts.at(-1).message, '笔记详情已读取。Linggan 接纳回执：笔记详情：已接纳；媒体观察：待本机交付；评论与回复：已接纳');
    assert.doesNotMatch(toasts.at(-1).message, /原始标题/);
  } finally {
    globalThis.window = originalWindow;
    globalThis.document = originalDocument;
  }
});

test('explicit manual detail action retains the media selection and local download workflow', async () => {
  const originalWindow = globalThis.window;
  const originalDocument = globalThis.document;
  let mediaDialogCalls = 0;
  let mediaDownloadCalls = 0;
  globalThis.window = { location: { href: 'https://www.xiaohongshu.com/explore/note_1' } };
  globalThis.document = {};

  try {
    const controller = createXhsPageController({
      MSG: {},
      assertPluginAuthorized: async () => ({ authorized: true }),
      collectComments: async () => ({ total: 0, comments: [] }),
      collectCommentImages: async () => ({ total: 0, images: [] }),
      collectNote: async () => ({
        images: ['https://example.com/one.jpg'],
        lingganDetailPackageDelivery: {
          state: 'acknowledged',
          lanes: { content: 'acknowledged', mediaSlots: 'acknowledged', comments: 'acknowledged' },
        },
      }),
      collectAuthor: async () => ({}),
      BatchNoteController: function BatchNoteController() {},
      BatchCommentController: function BatchCommentController() {},
      injectUI: () => {},
      toggleStopButton: () => {},
      togglePauseResumeButtons: () => {},
      showToast: () => {},
      showCommentLimitDialog: async () => ({}),
      showMediaDownloadDialog: async () => {
        mediaDialogCalls += 1;
        return { mediaTypes: ['images'], count: 1 };
      },
      showBatchSettingsDialog: async () => ({}),
      ensureTaskControlBar: () => {},
      updateTaskControlBar: () => {},
      hideTaskControlBar: () => {},
      isContextValid: () => true,
      reportDone: () => {},
      extractNoteId: () => 'note_1',
      sendToBackground: async () => ({}),
      downloadNoteMediaFromRecord: async (_note, options) => {
        mediaDownloadCalls += 1;
        assert.deepEqual(options, { mediaTypes: ['images'] });
        return { total: 1, success: 1, failed: 0 };
      },
    });
    const button = { dataset: { action: 'collectNoteWithManualMedia', params: '{}' } };
    await controller.handleButtonClick({
      target: { closest: (selector) => (selector === '.lgboom-btn' ? button : null) },
    });

    assert.equal(mediaDialogCalls, 1);
    assert.equal(mediaDownloadCalls, 1);
  } finally {
    globalThis.window = originalWindow;
    globalThis.document = originalDocument;
  }
});

test('detail receipt formatting keeps a terminal lane visible instead of collapsing it into a package success', () => {
  assert.deepEqual(formatXhsDetailDeliveryMessage({
    state: 'partial_delivery_failure',
    lanes: { content: 'acknowledged', mediaSlots: 'terminal', comments: 'pending' },
  }), {
    allAccepted: false,
    message: '笔记详情已读取。Linggan 接纳回执：笔记详情：已接纳；媒体观察：未接纳；评论与回复：待本机交付',
  });
});

test('manual discovery reviews the bounded list before saving and cancel never submits', async t => {
  const saved = { window: globalThis.window, document: globalThis.document };
  t.after(() => Object.assign(globalThis, saved));
  const base = 'https://www.xiaohongshu.com/user/profile/' + 'a'.repeat(24);
  globalThis.window = { location: new URL(base) };
  globalThis.document = {};
  const rows = ['b','c','d'].map((n,i) => ({ noteId:n.repeat(24), likes:i ? null : 0 }));
  const writes = [];
  let choice = null;
  const { controller } = createControllerHarness({
    showBatchSettingsDialog: async () => ({ count:2, reviewTargets:true }),
    discoverSurface: async () => rows,
    prepareDiscoveryReview: () => prepareDiscoveryReview(async dialog => {
      assert.equal(dialog.fields.length, 3);
      assert.equal(dialog.confirmText, '保存所选摘要');
      assert.match(dialog.fields[1].helpText, /0 赞/);
      assert.match(dialog.fields[2].helpText, /点赞未知/);
      return choice;
    }),
    submitDiscovery: async cards => { writes.push(cards); return { delivery:'local' }; },
  });
  const run = () => controller.handleButtonClick({target:{closest: () => ({
    dataset: { action:'discoverSurface', params: JSON.stringify({ mode:'profile' }) },
  })}});
  assert.equal((await run()).state, 'cancelled');
  choice = {};
  assert.equal((await run()).state, 'cancelled');
  assert.equal(writes.length, 0);
  choice = { [rows[0].noteId]: true };
  assert.equal((await run()).success, true);
  const link = base + '/' + rows[1].noteId;
  choice = { links:link + ' ' + link };
  assert.equal((await run()).success, true);
  choice = { links:base + '/' + rows[2].noteId };
  assert.match((await run()).message, /不在当前名单/);
  assert.deepEqual(writes, [[rows[0]], [rows[1]]]);
});

test('current-surface discovery submits only after its bounded page reader has returned cards', async () => {
  const originalWindow = globalThis.window;
  const originalDocument = globalThis.document;
  const order = [];
  let releaseCards;
  const cardRead = new Promise((resolve) => {
    releaseCards = resolve;
  });
  globalThis.window = {
    location: { href: 'https://www.xiaohongshu.com/search_result?keyword=ADHD' },
  };
  globalThis.document = {};
  try {
    const controller = createXhsPageController({
      MSG: {},
      collectComments: async () => ({ total: 0, comments: [] }),
      collectCommentImages: async () => ({ total: 0, images: [] }),
      collectNote: async () => ({}),
      collectAuthor: async () => ({}),
      BatchNoteController: function BatchNoteController() {},
      BatchCommentController: function BatchCommentController() {},
      injectUI: () => {},
      toggleStopButton: () => {},
      togglePauseResumeButtons: () => {},
      showToast: () => {},
      showCommentLimitDialog: async () => ({}),
      showMediaDownloadDialog: async () => false,
      showBatchSettingsDialog: async () => ({}),
      ensureTaskControlBar: () => {},
      updateTaskControlBar: () => {},
      hideTaskControlBar: () => {},
      isContextValid: () => true,
      reportDone: () => {},
      extractNoteId: () => 'note_1',
      sendToBackground: async () => ({}),
      downloadNoteMediaFromRecord: async () => ({}),
      discoverSurface: async ({ maximumQuota }) => {
        order.push(`read:${maximumQuota}`);
        return cardRead;
      },
      submitDiscovery: async (cards, context) => {
        order.push(`submit:${cards.length}`);
        assert.equal(context.query, 'ADHD');
        return { delivery: 'pending' };
      },
    });
    const button = { dataset: { action: 'discoverSurface', params: JSON.stringify({ mode: 'search', maximumQuota: 20 }) } };
    const pending = controller.handleButtonClick({
      target: { closest: (selector) => (selector === '.lgboom-btn' ? button : null) },
    });
    await Promise.resolve();
    assert.deepEqual(order, ['read:20']);
    releaseCards([{ noteId: 'note_1' }]);
    await pending;
    assert.deepEqual(order, ['read:20', 'submit:1']);
  } finally {
    globalThis.window = originalWindow;
    globalThis.document = originalDocument;
  }
});

test('xhs task UI falls back to TASK_STATE status when taskState carries a collection terminal status', () => {
  const { controller, taskBarStates } = createControllerHarness();

  controller.syncTaskUI({
    taskType: 'batchNotes',
    taskState: 'stopped',
    status: TASK_STATE.IDLE,
    current: 2,
    total: 5,
    message: '批量笔记已停止',
  });

  const stopped = taskBarStates.at(-1);
  assert.equal(stopped.taskState, TASK_STATE.IDLE);
  assert.equal(stopped.current, 2);
  assert.equal(stopped.total, 5);
});

test('xhs page controller does not duplicate page listeners on repeated init and cleans them', () => {
  const originalWindow = globalThis.window;
  const originalDocument = globalThis.document;
  const originalMutationObserver = globalThis.MutationObserver;
  const originalSetTimeout = globalThis.setTimeout;
  const originalClearTimeout = globalThis.clearTimeout;

  const added = [];
  const removed = [];
  const observers = [];
  const clearedTimers = [];
  let timerId = 0;

  globalThis.window = {
    location: { href: 'https://www.xiaohongshu.com/explore/note_1' },
    __lgboom_injecting: false,
  };
  globalThis.document = {
    body: {},
    querySelector: () => ({ className: 'lgboom-btn-group' }),
    addEventListener(type, handler) {
      added.push({ type, handler });
    },
    removeEventListener(type, handler) {
      removed.push({ type, handler });
    },
  };
  globalThis.MutationObserver = class TestMutationObserver {
    constructor(callback) {
      this.callback = callback;
      this.disconnected = false;
      observers.push(this);
    }

    observe(target, options) {
      this.target = target;
      this.options = options;
    }

    disconnect() {
      this.disconnected = true;
    }
  };
  globalThis.setTimeout = () => {
    timerId += 1;
    return timerId;
  };
  globalThis.clearTimeout = (id) => {
    if (id) clearedTimers.push(id);
  };

  try {
    const { controller } = createControllerHarness();
    controller.initPage();
    controller.initPage();

    assert.equal(observers.length, 1);
    assert.equal(added.filter((entry) => entry.type === 'click').length, 1);

    controller.cleanupPage();

    assert.equal(observers[0].disconnected, true);
    assert.equal(removed.length, 1);
    assert.equal(removed[0].handler, added[0].handler);
    assert.ok(clearedTimers.length >= 1);
  } finally {
    globalThis.window = originalWindow;
    globalThis.document = originalDocument;
    globalThis.MutationObserver = originalMutationObserver;
    globalThis.setTimeout = originalSetTimeout;
    globalThis.clearTimeout = originalClearTimeout;
  }
});

test('profile actions finish locally without claiming remote acceptance or leaving a busy badge', async () => {
  const originalWindow = globalThis.window;
  const originalDocument = globalThis.document;
  globalThis.window = { location: { href: 'https://www.xiaohongshu.com/user/profile/test' } };
  globalThis.document = { querySelector: selector => selector.includes('.user-name') ? { textContent: '测试' } : null };
  try {
    for (const [delivery, tone] of [['local', 'success'], ['acknowledged', 'success'], ['rejected', 'warning'], ['pending', 'info']]) {
      const toasts = [];
      const { controller } = createControllerHarness({
        collectAuthor: async () => ({ name: '测试', lingganDelivery: { delivery } }),
        discoverSurface: async () => ({ cards: [{ noteId: 'test' }], discoveryMeta: { stopReason: 'target_reached' } }),
        submitDiscovery: async () => ({ delivery }),
        showToast: (message, type) => toasts.push({ message, type }),
      });
      for (const action of ['collectAuthor', 'discoverSurface']) {
        const button = { dataset: { action, params: JSON.stringify({ mode: 'profile', maximumQuota: 1 }) } };
        const result = await controller.handleButtonClick({
          target: { closest: selector => selector === '.lgboom-btn' ? button : null },
        });
        assert.equal(result.delivery, delivery);
        const toast = toasts.at(-1);
        if (delivery === 'local') assert.match(toast.message, /已保存到本机/);
        assert.equal(toast.type, tone, action + ' ' + delivery);
      }
    }
  } finally {
    globalThis.window = originalWindow;
    globalThis.document = originalDocument;
  }
});

test('manual search decodes the displayed keyword and counts candidates before selection', async t => {
  const saved = { window: globalThis.window, document: globalThis.document };
  t.after(() => Object.assign(globalThis, saved));
  const term = '读写障碍';
  const location = new URL('https://www.xiaohongshu.com/search_result');
  location.searchParams.set('keyword', encodeURIComponent(term));
  globalThis.window = { location };
  globalThis.document = {};
  const rows = ['b','c','d'].map((n,i) => ({ noteId:n.repeat(24), _discoveryOrder:i }));
  let savedResult;
  const { controller } = createControllerHarness({
    showBatchSettingsDialog: async () => ({ count:2, reviewTargets:true }),
    discoverSurface: async () => rows,
    prepareDiscoveryReview: () => async cards => [cards[1]],
    submitDiscovery: async (cards, context) => { savedResult = { cards, context }; return { delivery:'local' }; },
  });
  const result = await controller.handleButtonClick({target:{closest: () => ({
    dataset: { action:'discoverSurface', params: JSON.stringify({ mode:'search' }) },
  })}});
  assert.equal(result.success, true);
  assert.deepEqual(savedResult.cards, [rows[1]]);
  assert.equal(savedResult.context.query, term);
  assert.equal(savedResult.context.candidateCount, 2);
  assert.equal(savedResult.context.batchSelectionMode, 'search_order');
});

test('preset detail reads the requested work with comments disabled while standalone detail keeps its default', async (t) => {
  const calls = [];
  globalThis.window = { location: new URL('https://www.xiaohongshu.com/explore/note_1'), document: {} };
  globalThis.document = window.document;
  t.after(() => { delete globalThis.window; delete globalThis.document; });
  const { controller } = createControllerHarness({ collectNote: async (_win, options) => {
    calls.push(options);
    return { noteId: 'note_1', lingganDelivery: { delivery: 'local' } };
  } });
  const click = (params) => controller.handleButtonClick({
    target: { closest: () => ({ dataset: { action: 'collectNote', params: JSON.stringify(params) } }) },
  });
  assert.equal((await click({ expectedContentId: 'note_1', includeComments: false })).success, true);
  assert.equal((await click({})).success, true);
  assert.equal(calls[0].expectedNoteId, 'note_1');
  assert.equal(calls[0].includeComments, false);
  assert.equal(calls[1].includeComments, undefined);
});

test('a manual preset surfaces a risk stop while preserving the scheduled page receipt for acquired evidence', async (t) => {
  globalThis.window = { location: new URL('https://www.xiaohongshu.com/explore/note_1'), document: {} };
  globalThis.document = window.document;
  t.after(() => { delete globalThis.window; delete globalThis.document; });
  const { controller } = createControllerHarness({ collectComments: async () => ({
    total: 2, collectionState: 'partial', stopReason: 'risk_control', lingganDelivery: { delivery: 'pending' },
  }) });
  const collect = (params) => controller.handleButtonClick({
    target: { closest: () => ({ dataset: { action: 'collectComment', params: JSON.stringify(params) } }) },
  });
  const manual = await collect({ triggerSource: 'popup_manual', expectedContentId: 'note_1' });
  assert.equal(manual.success, false);
  assert.equal(manual.state, 'stopped');
  assert.equal(manual.delivery, 'pending');
  const scheduled = await collect({ taskSpec: { source: 'scheduled', target: { contentExternalId: 'note_1' }, capabilitiesRequested: ['comments'] } });
  assert.equal(scheduled.success, true);
  assert.equal(scheduled.state, 'page_read_completed');
  assert.equal(scheduled.delivery, 'pending');
});

for (const succeeded of [0, 1, 2]) {
  test(`manual XHS batch reports and persists ${succeeded} of 2 captures`, async t => {
    const saved = { window: globalThis.window, document: globalThis.document, chrome: globalThis.chrome };
    t.after(() => Object.assign(globalThis, saved));
    const messages = [], notices = [];
    globalThis.window = { location: new URL('https://www.xiaohongshu.com/user/profile/abc') };
    globalThis.document = {
      querySelector: selector => selector === '#userPostedFeeds' ? { nodeType: 1 } : null,
      querySelectorAll: () => [],
    };
    globalThis.chrome = { runtime: { id: 'fixture', sendMessage: message => messages.push(message) } };
    const batch = new BatchNoteController();
    batch._captureOneNote = async note => {
      if (batch.collected.length >= succeeded) return false;
      batch.collected.push(note);
      return true;
    };
    batch._throttleAfterOne = async () => {};
    batch._cleanupAfterLoop = async () => { batch.isRunning = false; };
    const { controller } = createControllerHarness({
      BatchNoteController: function () { return batch; },
      manualBatchSettings: async () => ({
        count: 2, pickedIds: ['a', 'b'],
        selectTargets: async () => ['a', 'b'].map((noteId, _discoveryOrder) => ({ noteId, _discoveryOrder })),
      }),
      showToast: (message, tone) => notices.push({ message, tone }),
    });
    const button = { dataset: { action: 'batchNotes', params: JSON.stringify({ mode: 'profile' }) } };
    const result = await controller.handleButtonClick({ target: { closest: () => button } });
    const run = await localExecutionStore.getById(batch.collectionRunId);
    assert.equal(run.itemsSucceeded, succeeded);
    assert.equal(run.itemsFailed, 2 - succeeded);
    assert.equal(run.status, succeeded ? 'done' : 'failed');
    assert.equal(result.success, succeeded > 0);
    assert.equal(result.state, ['page_read_failed', 'page_read_partial', 'page_read_completed'][succeeded]);
    assert.equal(notices.at(-1).tone, ['error', 'warning', 'success'][succeeded]);
    if (!succeeded) {
      assert.equal(batch.state, TASK_STATE.ERROR);
      assert.equal(messages.some(m => m.type === 'batchNotes' && m.phase === 'done'), false);
      assert.match(result.message, /失败/);
    } else if (succeeded === 1) {
      assert.match(result.message, /成功 1 篇.*失败 1 篇/);
    }
  });
}


test('a detail read whose local write fails never counts as a saved note', async t => {
  const saved = { window: globalThis.window, document: globalThis.document };
  t.after(() => Object.assign(globalThis, saved));
  globalThis.window = {};
  globalThis.document = { title: '' };
  const batch = new BatchNoteController();
  batch.isRunning = true;
  batch._collectDetailPackage = async () => ({ noteId: 'a' });
  const write = t.mock.method(noteStore, 'upsert', async () => {
    batch.isRunning = false;
    throw new Error('写入失败');
  });
  await assert.rejects(batch._collectCurrentDetailNote({ noteId: 'a' }), /详情采集失败/);
  assert.equal(write.mock.callCount(), 1);
  assert.deepEqual(batch.collected, []);
});
