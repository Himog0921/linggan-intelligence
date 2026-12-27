import { detectDouyinCollectionContext, resolveDouyinCollectionList } from '../platforms/douyin/pageDetector.js';
import { LINGGAN_RUNTIME_ACTION } from '../linggan/runtimeActions.js';
import { sendToBackground } from '../shared/messaging.js';
import { clearPendingRepairTarget, PENDING_REPAIR_STORAGE_KEY, readPendingRepairTarget } from '../shared/capturePresets.js';
import { pageWorkId } from '../shared/targetIdentity.js';
import { formatNoteMarkdown } from '../shared/markdownExport.js';
import { parseObservedCount } from '../shared/utils.js';
import {
  BROWSE_RADAR_ENABLED_KEY,
  extractPassivePageSnapshot,
  isBrowseRadarEnabled,
} from '../shared/browseRadar.js';

const OWNED_NODES = '.lgboom-card-badge, .lgboom-picker-check, .lgboom-picker-dock, .lgboom-repair-banner';

function isAwarenessMutation({ target, addedNodes, removedNodes }) {
  if (target.closest?.(`[data-lgboom-awareness-slot], ${OWNED_NODES}`)) return true;
  return [...addedNodes, ...removedNodes].every((node) => node.matches?.(OWNED_NODES));
}

function findCardContainer(anchor) {
  if (!anchor) return null;
  return anchor.closest('section.note-item, .note-item, [data-e2e="scroll-list"] > li, li[class*="item"], div[class*="note-item"], div[class*="video-card"]')
    || anchor.parentElement;
}

export function extractVisibleCardLikes(card, platform = 'xhs') {
  if (!card) return null;
  if (platform === 'douyin') {
    const likeNode = card.querySelector?.('[data-e2e*="like"], [class*="like-count"], [class*="digg"]');
    const direct = parseObservedCount(likeNode?.textContent);
    if (direct !== null) return direct;
    const lines = String(card.innerText || card.textContent || '').split(/\n+/).map((s) => s.trim()).filter(Boolean);
    for (const line of lines.slice(0, 4)) {
      if (/^(?:图文|合集|\d{1,2}:\d{2}(?::\d{2})?)$/.test(line)) continue;
      if (/^\d+(?:\.\d+)?[万亿wW]?$/.test(line)) {
        const parsed = parseObservedCount(line);
        if (parsed !== null) return parsed;
      }
    }
    return null;
  }
  // The like button can place an icon span before the count. A selector list
  // matches DOM order, so prioritize the count explicitly.
  const counter = card.querySelector?.('.like-wrapper .count')
    || card.querySelector?.('.like-wrapper, [class*="like-count"]');
  return parseObservedCount(counter?.textContent);
}

function formatBadgeText(status) {
  if (!status?.collected) return null;
  if (status.seedOnly) return { text: '仅摘要', tone: 'seed' };
  if (status.gapRootCount > 0) return { text: `已采 · 缺${status.gapRootCount}楼`, tone: 'gap' };
  if (Number.isFinite(status.storedCommentCount) && status.storedCommentCount > 0) {
    const denom = Number.isFinite(status.pageCommentCount) ? `/${status.pageCommentCount}` : '';
    return { text: `已采 · 评${status.storedCommentCount}${denom}`, tone: 'ok' };
  }
  return { text: '已采', tone: 'ok' };
}

function createBadgeElement(badgeInfo) {
  const pill = document.createElement('span');
  pill.className = `lgboom-card-badge lgboom-card-badge--${badgeInfo.tone}`;
  pill.textContent = badgeInfo.text;
  pill.title = '已存状态';
  return pill;
}

export function createPageAwareness({
  platform = 'xhs',
  onRunPreset,
  onStartRepair,
  onStartPickedBatch,
  onShowToast,
} = {}) {
  const statusCache = new Map();
  let scanTimer = null;
  let radarTimer = null;
  let lastRadarWorkId = '';
  let observer = null;
  let lastUrl = '';
  let pickerActive = false;
  let likesThresholdDraft = '500';
  const pickedIds = new Set();
  const workIdFor = (url) => pageWorkId(url, platform, { baseUrl: location.origin });

  function schedulePassiveRadar(detailId) {
    clearTimeout(radarTimer);
    if (!detailId || detailId === lastRadarWorkId) return;
    radarTimer = setTimeout(async () => {
      radarTimer = null;
      if (workIdFor(location.href) !== detailId) return;
      const enabled = await isBrowseRadarEnabled();
      if (!enabled) return;
      const snapshot = extractPassivePageSnapshot(document, window, platform);
      if (!snapshot) return;
      lastRadarWorkId = detailId;
      void sendToBackground(
        LINGGAN_RUNTIME_ACTION.BROWSE_RADAR_ACTION,
        { op: 'record', item: snapshot },
        { timeoutMs: 4000 },
      ).catch(() => {});
    }, 1800);
  }

  async function lookupIds(ids = [], { force = false } = {}) {
    const missing = [...new Set(ids.filter((id) => id && (force || !statusCache.has(id))))];
    if (!missing.length) return;
    try {
      for (let offset = 0; offset < missing.length; offset += 120) {
        const noteIds = missing.slice(offset, offset + 120);
        const res = await sendToBackground(
          LINGGAN_RUNTIME_ACTION.LOOKUP_LOCAL_STATUS,
          { noteIds, platform },
          { timeoutMs: 5000 },
        );
        if (!res?.success || !res.statuses) continue;
        for (const id of noteIds) {
          statusCache.set(id, res.statuses[id] || { collected: false, noteId: id });
        }
      }
    } catch {
      // Passive local lookup must never disturb page usage.
    }
  }

  function updateCollapsedDot(status) {
    const dot = document.querySelector('[data-lgboom-capsule-dot]');
    if (!dot) return;
    if (!status?.collected) {
      dot.style.background = '#d4cec0';
    } else if (status.gapRootCount > 0) {
      dot.style.background = '#ffcc00';
    } else if (status.seedOnly) {
      dot.style.background = '#3bb8d8';
    } else {
      dot.style.background = '#7dd87a';
    }
  }

  function ensureRepairBanner(repair) {
    const existing = document.querySelector('.lgboom-repair-banner');
    const key = repair ? `${repair.noteId}:${repair.rootCommentId}:${repair.createdAt}` : '';
    if (existing && existing.dataset.repairKey === key) return;
    existing?.remove();
    if (!repair) return;
    const banner = document.createElement('div');
    banner.className = 'lgboom-repair-banner';
    banner.dataset.repairKey = key;
    const tail = repair.rootCommentId.slice(-6);
    const title = document.createElement('div');
    title.className = 'lgboom-repair-banner-title';
    title.textContent = `补采楼层 · 尾号 ${tail}${repair.missing != null ? `（缺 ${repair.missing} 条）` : ''}`;

    const detail = document.createElement('div');
    detail.className = 'lgboom-repair-banner-detail';
    detail.textContent = [repair.rootAuthor ? `@${repair.rootAuthor}` : '', repair.rootSnippet || repair.rootCommentId].filter(Boolean).join('：');

    const actions = document.createElement('div');
    actions.className = 'lgboom-repair-banner-actions';

    const goBtn = document.createElement('button');
    goBtn.type = 'button';
    goBtn.className = 'lgboom-ux-chip lgboom-ux-chip--primary';
    goBtn.textContent = '补采本楼';
    goBtn.addEventListener('click', () => {
      void clearPendingRepairTarget();
      banner.remove();
      onStartRepair?.(repair);
    });

    const closeBtn = document.createElement('button');
    closeBtn.type = 'button';
    closeBtn.className = 'lgboom-ux-chip';
    closeBtn.textContent = '关闭';
    closeBtn.addEventListener('click', () => {
      void clearPendingRepairTarget();
      banner.remove();
    });

    actions.append(goBtn, closeBtn);
    banner.append(title, detail, actions);
    document.body.appendChild(banner);
  }

  function renderDetailSlot(workId, status) {
    updateCollapsedDot(status);
    const slot = document.querySelector('[data-lgboom-awareness-slot]');
    if (!slot?.getAttribute('data-lgboom-awareness-slot')?.includes('detail')) return;

    const key = JSON.stringify([workId, status?.collected, status?.seedOnly, status?.gapRootCount,
      status?.storedCommentCount, status?.pageCommentCount]);
    if (slot.dataset.awarenessKey === key && slot.firstElementChild) return;
    slot.dataset.awarenessKey = key;
    slot.replaceChildren();

    const statusBar = document.createElement('div');
    statusBar.className = 'lgboom-awareness-pill';
    if (!status?.collected) {
      statusBar.dataset.tone = 'idle';
      statusBar.textContent = status ? '未采集' : '待核对';
    } else if (status.seedOnly) {
      statusBar.dataset.tone = 'seed';
      statusBar.textContent = '仅摘要';
    } else if (status.gapRootCount > 0) {
      statusBar.dataset.tone = 'gap';
      statusBar.textContent = `已采 · 缺 ${status.gapRootCount} 楼`;
    } else {
      statusBar.dataset.tone = 'ok';
      const denom = Number.isFinite(status.pageCommentCount) ? `/${status.pageCommentCount}` : '';
      statusBar.textContent = `已采 · 评 ${status.storedCommentCount ?? '—'}${denom}`;
    }
    slot.appendChild(statusBar);

    const quickRow = document.createElement('div');
    quickRow.className = 'lgboom-awareness-quick-row';

    const deepBtn = document.createElement('button');
    deepBtn.type = 'button';
    deepBtn.className = 'lgboom-ux-chip lgboom-ux-chip--primary';
    deepBtn.textContent = '一键深挖';
    deepBtn.addEventListener('click', () => onRunPreset?.('deep_viral'));

    quickRow.append(deepBtn);

    if (status?.collected) {
      const mdBtn = document.createElement('button');
      mdBtn.type = 'button';
      mdBtn.className = 'lgboom-ux-chip';
      mdBtn.textContent = 'MD';
      mdBtn.title = '复制 Markdown';
      mdBtn.addEventListener('click', async () => {
        try {
          const agg = await sendToBackground(LINGGAN_RUNTIME_ACTION.GET_NOTE_AGGREGATE, { noteId: workId, platform }, { timeoutMs: 8000 });
          if (!agg?.success || !agg.data?.note) {
            onShowToast?.('尚未采集该作品', 'warning');
            return;
          }
          const md = formatNoteMarkdown(agg.data);
          await navigator.clipboard.writeText(md);
          onShowToast?.('已复制 Markdown', 'success');
        } catch {
          onShowToast?.('复制失败', 'warning');
        }
      });
      quickRow.appendChild(mdBtn);
    }

    slot.appendChild(quickRow);

  }

  function renderListSlot() {
    const slot = document.querySelector('[data-lgboom-awareness-slot]');
    if (!slot) return;
    const key = slot.getAttribute('data-lgboom-awareness-slot') || '';
    if (key.includes('detail')) return;

    const renderKey = `list:${pickerActive}:${pickedIds.size}`;
    if (slot.dataset.awarenessKey === renderKey && slot.firstElementChild) return;
    slot.dataset.awarenessKey = renderKey;
    slot.replaceChildren();

    const pickBtn = document.createElement('button');
    pickBtn.type = 'button';
    pickBtn.className = `lgboom-ux-inline-btn${pickerActive ? ' is-active' : ''}`;
    pickBtn.textContent = pickerActive ? `退出挑选 (${pickedIds.size})` : '卡片挑选';
    pickBtn.title = '勾选页面作品';
    pickBtn.addEventListener('click', () => togglePicker());

    slot.appendChild(pickBtn);
  }

  function renderPickerDock() {
    document.querySelectorAll('.lgboom-picker-dock').forEach((el) => el.remove());
    if (!pickerActive) return;

    const dock = document.createElement('div');
    dock.className = 'lgboom-picker-dock';

    const count = document.createElement('span');
    count.className = 'lgboom-picker-count';
    count.textContent = `已挑 ${pickedIds.size} 篇`;

    const makeBtn = (label, handler, primary = false) => {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = `lgboom-ux-chip${primary ? ' lgboom-ux-chip--primary' : ''}`;
      btn.textContent = label;
      btn.addEventListener('click', handler);
      return btn;
    };

    const selectAllVisible = (skipCollected) => {
      document.querySelectorAll('[data-lgboom-card-id]').forEach((card) => {
        const id = card.getAttribute('data-lgboom-card-id');
        if (!id) return;
        const st = statusCache.get(id);
        if (skipCollected && st?.collected && !st.seedOnly) {
          pickedIds.delete(id);
        } else {
          pickedIds.add(id);
        }
      });
      syncPickerOverlays();
      renderPickerDock();
      renderListSlot();
    };

    const selectByLikesThreshold = (rawThreshold) => {
      const minLikes = parseObservedCount(rawThreshold);
      if (minLikes === null || minLikes <= 0) {
        onShowToast?.('请输入大于 0 的赞数门槛', 'warning');
        return;
      }
      let matched = 0;
      document.querySelectorAll('[data-lgboom-card-id]').forEach((card) => {
        const id = card.getAttribute('data-lgboom-card-id');
        if (!id) return;
        const st = statusCache.get(id);
        if (st?.collected && !st.seedOnly) return;
        const likes = extractVisibleCardLikes(card, platform);
        if (likes !== null && likes >= minLikes) {
          pickedIds.add(id);
          matched += 1;
        }
      });
      syncPickerOverlays();
      renderPickerDock();
      renderListSlot();
      onShowToast?.(
        matched > 0
          ? `已勾选 ${matched} 篇赞 ≥ ${minLikes.toLocaleString('zh-CN')} 的未采作品`
          : `当前可见卡片中暂无赞 ≥ ${minLikes.toLocaleString('zh-CN')} 的未采作品`,
        matched > 0 ? 'success' : 'info',
      );
    };

    const thresholdWrap = document.createElement('label');
    thresholdWrap.className = 'lgboom-picker-threshold';
    const thresholdLabel = document.createElement('span');
    thresholdLabel.textContent = '赞 ≥';
    const thresholdInput = document.createElement('input');
    thresholdInput.type = 'text';
    thresholdInput.inputMode = 'numeric';
    thresholdInput.className = 'lgboom-picker-threshold-input';
    thresholdInput.value = likesThresholdDraft;
    thresholdInput.placeholder = '500';
    thresholdInput.setAttribute('aria-label', '按点赞门槛勾选');
    thresholdInput.addEventListener('input', () => {
      likesThresholdDraft = thresholdInput.value.replace(/[^\d万wW.]/g, '').slice(0, 8);
      thresholdInput.value = likesThresholdDraft;
    });
    thresholdInput.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') {
        e.preventDefault();
        selectByLikesThreshold(thresholdInput.value);
      }
    });
    thresholdWrap.append(thresholdLabel, thresholdInput);

    dock.append(
      count,
      thresholdWrap,
      makeBtn('按赞选', () => selectByLikesThreshold(thresholdInput.value)),
      makeBtn('跳过已采', () => selectAllVisible(true)),
      makeBtn('全选', () => selectAllVisible(false)),
      makeBtn('清空', () => {
        pickedIds.clear();
        syncPickerOverlays();
        renderPickerDock();
        renderListSlot();
      }),
      makeBtn('采作品', () => {
        const ids = [...pickedIds];
        if (!ids.length) {
          onShowToast?.('请先勾选作品', 'warning');
          return;
        }
        togglePicker(false);
        onStartPickedBatch?.('notes', ids);
      }, true),
      makeBtn('采评论', () => {
        const ids = [...pickedIds];
        if (!ids.length) {
          onShowToast?.('请先勾选作品', 'warning');
          return;
        }
        togglePicker(false);
        onStartPickedBatch?.('comments', ids);
      }),
      makeBtn('退出', () => togglePicker(false)),
    );
    document.body.appendChild(dock);
  }

  function syncPickerOverlays() {
    document.querySelectorAll('[data-lgboom-card-id]').forEach((card) => {
      const id = card.getAttribute('data-lgboom-card-id');
      let box = card.querySelector('.lgboom-picker-check');
      if (!pickerActive) {
        if (box) box.remove();
        card.classList.remove('lgboom-card-picked');
        return;
      }
      if (!box) {
        box = document.createElement('button');
        box.type = 'button';
        box.className = 'lgboom-picker-check';
        box.setAttribute('aria-label', '勾选此作品');
        box.addEventListener('click', (event) => {
          event.preventDefault();
          event.stopPropagation();
          const cardId = card.getAttribute('data-lgboom-card-id');
          if (pickedIds.has(cardId)) pickedIds.delete(cardId);
          else pickedIds.add(cardId);
          syncPickerOverlays();
          renderPickerDock();
          renderListSlot();
        });
        const pos = getComputedStyle(card).position;
        if (pos === 'static') card.style.position = 'relative';
        card.appendChild(box);
      }
      const checked = pickedIds.has(id);
      const mark = checked ? '✓' : '';
      if (box.textContent !== mark) box.textContent = mark;
      box.dataset.checked = checked ? 'true' : 'false';
      card.classList.toggle('lgboom-card-picked', checked);
    });
  }

  function togglePicker(nextState) {
    pickerActive = typeof nextState === 'boolean' ? nextState : !pickerActive;
    if (!pickerActive) pickedIds.clear();
    syncPickerOverlays();
    renderPickerDock();
    renderListSlot();
    return { active: pickerActive, selectedCount: pickedIds.size };
  }

  async function scanVisibleCards({ force = false } = {}) {
    const selector = platform === 'douyin'
      ? 'a[href*="/video/"], a[href*="/note/"]'
      : 'a[href*="/explore/"], a[href*="/discovery/item/"], a[href*="/user/profile/"]';
    const collection = platform === 'douyin' ? detectDouyinCollectionContext() : null;
    const isCollection = collection && (collection.isCollectionPage || collection.isCollectionTab);
    const scope = isCollection ? resolveDouyinCollectionList(document, collection) : document;
    const anchors = scope?.querySelectorAll(selector) || [];
    const cardMap = new Map();
    for (const anchor of anchors) {
      if (anchor.closest('.lgboom-btn-group, .lgboom-dy-btn-group, .lgboom-picker-dock')) continue;
      const id = workIdFor(anchor.getAttribute('href') || anchor.href);
      if (!id || cardMap.has(id)) continue;
      const card = findCardContainer(anchor);
      if (!card || card === document.body || card.clientHeight < 60) continue;
      card.setAttribute('data-lgboom-card-id', id);
      cardMap.set(id, card);
    }

    if (platform === 'douyin' && !isCollection) {
      document.querySelectorAll('#waterFallScrollContainer [id^="waterfall_item_"]').forEach((card) => {
        const id = card.id.match(/^waterfall_item_(\d{15,22})$/)?.[1];
        if (!id || cardMap.has(id) || card.clientHeight < 60) return;
        card.setAttribute('data-lgboom-card-id', id);
        cardMap.set(id, card);
      });
    }
    const ids = [...cardMap.keys()];
    if (!ids.length) return;
    await lookupIds(ids, { force });

    for (const [id, card] of cardMap) {
      const status = statusCache.get(id);
      const badgeInfo = formatBadgeText(status);
      const existing = card.querySelector('.lgboom-card-badge');
      if (!badgeInfo) {
        if (existing) existing.remove();
        continue;
      }
      if (existing) {
        if (existing.textContent !== badgeInfo.text) existing.textContent = badgeInfo.text;
        existing.className = `lgboom-card-badge lgboom-card-badge--${badgeInfo.tone}`;
      } else {
        const pos = getComputedStyle(card).position;
        if (pos === 'static') card.style.position = 'relative';
        card.appendChild(createBadgeElement(badgeInfo));
      }
    }

    if (pickerActive) syncPickerOverlays();
  }

  async function refresh({ force = false } = {}) {
    const currentHref = location.href;
    if (currentHref !== lastUrl) {
      lastUrl = currentHref;
      if (pickerActive) togglePicker(false);
    }
    const detailId = workIdFor(currentHref);
    if (detailId) {
      const [, repair] = await Promise.all([
        lookupIds([detailId], { force }),
        readPendingRepairTarget({ noteId: detailId, platform }),
      ]);
      if (location.href !== currentHref) return;
      renderDetailSlot(detailId, statusCache.get(detailId));
      ensureRepairBanner(repair);
      schedulePassiveRadar(detailId);
    } else {
      clearTimeout(radarTimer);
      ensureRepairBanner(null);
      renderListSlot();
      await scanVisibleCards({ force });
    }
  }

  function scheduleRefresh(delayMs = 450) {
    clearTimeout(scanTimer);
    scanTimer = setTimeout(() => {
      scanTimer = null;
      void refresh();
    }, delayMs);
  }

  function onStorageChange(changes, area) {
    if (area === 'local' && changes[PENDING_REPAIR_STORAGE_KEY]) scheduleRefresh(0);
    if (area === 'local' && changes[BROWSE_RADAR_ENABLED_KEY]) {
      lastRadarWorkId = '';
      scheduleRefresh(200);
    }
  }

  function start() {
    scheduleRefresh(600);
    if (!observer && document.body) {
      observer = new MutationObserver((records) => {
        if (location.href !== lastUrl || records.some((record) => !isAwarenessMutation(record))) scheduleRefresh(650);
      });
      observer.observe(document.body, { childList: true, subtree: true });
      globalThis.chrome?.storage?.onChanged?.addListener(onStorageChange);
    }
  }

  function destroy() {
    clearTimeout(scanTimer);
    clearTimeout(radarTimer);
    observer?.disconnect();
    globalThis.chrome?.storage?.onChanged?.removeListener(onStorageChange);
    observer = null;
    if (pickerActive) togglePicker(false);
  }

  return {
    start,
    destroy,
    refresh,
    togglePicker,
    getCurrentWorkId: () => workIdFor(location.href),
  };
}
