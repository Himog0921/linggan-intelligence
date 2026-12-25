import { parseObservedCount } from '../shared/utils.js';
import { extractPlatformLinksFromText } from '../shared/shareLinks.js';
import { localExecutionStore } from './localExecutionStore.js';
import { observeXhsAccountFromDocument } from './accountEligibilityProbe.js';
import { LINGGAN_RUNTIME_ACTION } from './runtimeActions.js';

const idOf = row => String(row.awemeId || row.noteId || '').trim();

export function sourceKey(url) {
  const page = new URL(url);
  const search = new URLSearchParams();
  for (const key of ['keyword', 'q', 'type', 'sort_type', 'publish_time', 'duration', 'filter_duration']) {
    if (page.searchParams.has(key)) search.set(key, page.searchParams.get(key));
  }
  return page.origin + page.pathname + '?' + search;
}

export function batchCandidates(rows) {
  const unique = new Map();
  for (const row of rows) {
    const id = idOf(row);
    if (id && !unique.has(id)) unique.set(id, row);
  }
  return unique;
}

export function pendingIds(run) {
  if (!run?.manualScope || run.summaryOnly || run.status === 'stopped' || run.externalTaskId) return [];
  const statuses = new Map((run.resumeCheckpoint?.resultStatuses || []).map(row => [row.targetId, row]));
  return run.manualScope.ids.filter(id => {
    const row = statuses.get(id);
    return !row?.ok || row.error || (row.collectionState && row.collectionState !== 'complete')
      || row.analysisUsability === 'not_usable';
  });
}

export function matchLinks(text, platform) {
  const trimmed = String(text || '').trim();
  if (!trimmed) return [];
  const extracted = extractPlatformLinksFromText(trimmed, platform);
  if (extracted.shortLinks.length > 0 && extracted.ids.length === 0) {
    throw new Error('检测到短链接，暂无法自动展开，请在浏览器打开后复制完整作品链接。');
  }
  if (!extracted.hasUrls) {
    throw new Error('请粘贴完整作品链接，每行一条。');
  }
  if (extracted.mismatched.length > 0 && extracted.ids.length === 0) {
    throw new Error('链接与当前平台不匹配，请使用作品长链接。');
  }
  if (extracted.ids.length === 0) {
    throw new Error('请粘贴完整作品链接，每行一条。');
  }
  return extracted.ids;
}

function accountId(platform) {
  if (platform !== 'xhs') return '';
  return observeXhsAccountFromDocument(document)?.rawPlatformAccountId || '';
}

async function lookupCollectedMap(ids, platform) {
  if (!ids.length || !globalThis.chrome?.runtime?.sendMessage) return {};
  try {
    const res = await chrome.runtime.sendMessage({
      action: LINGGAN_RUNTIME_ACTION.LOOKUP_LOCAL_STATUS,
      noteIds: ids,
      platform,
    });
    return res?.success && res.statuses ? res.statuses : {};
  } catch {
    return {};
  }
}

async function chooseIds(candidates, { platform, taskType, dialog, settings, page, account, pending }) {
  let ids = [...candidates.keys()];
  if (pending) {
    ids = pending;
  } else if (Array.isArray(settings.pickedIds) && settings.pickedIds.length > 0) {
    ids = [...new Set(settings.pickedIds)];
  } else if (settings.reviewTargets) {
    if (!ids.length) throw new Error(settings.topByLikes ? '当前未找到显示点赞数的作品，请改用页面顺序。' : '当前未找到作品，请加载列表后重试。');
    const localStatuses = await lookupCollectedMap(ids, platform);
    const first = candidates.values().next().value;
    const fields = [{ name: 'links', type: 'textarea', label: '按链接或分享文案筛选当前名单（填写后以链接为准）' }];
    for (const [id, row] of candidates) {
      const type = row.type === 'normal' ? '图文' : row.type === 'video' ? '视频' : '类型待核对';
      const title = String(row.titleHint || row.title || '').trim().slice(0, 22) || '未显示标题';
      const status = localStatuses[id] || null;
      const likesNum = parseObservedCount(row.likes);
      fields.push({
        name: id,
        type: 'checkbox',
        defaultValue: true,
        isCandidate: true,
        collected: Boolean(status?.collected),
        seedOnly: Boolean(status?.seedOnly),
        likesValue: likesNum,
        thumbnail: row.cover || row.coverUrl || row.coverImg || '',
        label: [row.__topRank ? '点赞第 ' + row.__topRank : '', type, taskType === 'discoverSurface' || (row.cardOnly && taskType === 'batchNotes') ? '仅摘要' : '', title].filter(Boolean).join(' · '),
        helpText: id + (likesNum != null ? ' · ' + row.likes + ' 赞' : ' · 点赞未知') + (status?.collected ? (status.seedOnly ? ' · 本机已有摘要' : ' · 本机已采') : ''),
      });
    }
    const picked = await dialog({ title: '核对作品', fields, confirmText: taskType === 'discoverSurface' ? '保存所选摘要' : '采集所选',
      description: '去重后 ' + ids.length + ' 篇 · ' + (settings.topByLikes
        ? first?.rankedCount ? '已加载 ' + first.candidateCount + ' 篇，' + first.rankedCount + ' 篇有赞数，按页面顺序执行'
          : first?.candidateCount ? '在已加载的 ' + first.candidateCount + ' 篇中按赞排序' : '仅在已发现作品中按赞排序'
        : '按页面顺序') });
    if (!picked) return [];
    ids = picked.links?.trim() ? matchLinks(picked.links, platform) : ids.filter(id => picked[id]);
  }
  if (page !== sourceKey(window.location.href) || (account && accountId(platform) !== account)) {
    throw new Error('页面或账号已变化，请回到原列表重新选择。');
  }
  const missing = ids.filter(id => !candidates.has(id));
  if (missing.length) throw new Error('有 ' + missing.length + ' 篇不在当前名单，尚未执行。请加载原列表后重试。');
  return ids;
}

// Discovery has no per-work execution or recovery checkpoint.
export function prepareDiscoveryReview(dialog) {
  const page = sourceKey(window.location.href);
  const account = accountId('xhs');
  return async rows => {
    const candidates = batchCandidates(rows);
    const ids = await chooseIds(candidates, {
      platform: 'xhs', taskType: 'discoverSurface', settings: { reviewTargets: true }, page, account, dialog,
    });
    return ids.map(id => candidates.get(id));
  };
}

// Keep only public ids, selection settings and the page scope. On resume all
// targets must be found again on the same surface, with fresh page references.
export async function manualSettings(platform, taskType, dialog, configure) {
  const page = sourceKey(window.location.href);
  const account = accountId(platform);
  const previous = await localExecutionStore.latestManual(platform, taskType, page);
  const pending = pendingIds(previous);
  let settings;
  let resume = false;
  if (pending.length) {
    const scope = previous.manualScope;
    const allowed = !scope.account || scope.account === account;
    const choice = await dialog({
      title: '上次采集', confirmText: '继续',
      description: allowed ? '还有 ' + pending.length + ' 篇未完成。请确认当前账号与上次一致，原任务已停止运行。'
        : '当前账号无法与原账号核对，请切回原账号后重试。',
      fields: [{ name: 'action', type: 'select', label: '操作', defaultValue: 'new', options: [
        { value: 'new', label: '设置新任务' },
        ...(allowed ? [{ value: 'resume', label: '已核对账号，仅重读未完成作品' }] : []),
        { value: 'stop', label: '放弃此次恢复' },
      ] }],
    });
    if (!choice) return null;
    if (choice.action === 'stop') {
      await localExecutionStore.markStopped(previous.collectionRunId, { stopReason: 'manual_stop' });
      return null;
    }
    resume = choice.action === 'resume' && allowed;
    if (resume) settings = scope.settings;
  }
  settings ||= await configure();
  if (!settings) return null;
  async function selectTargets(rows, runId) {
    const candidates = batchCandidates(rows);
    const ids = await chooseIds(candidates, {
      platform, taskType, dialog, settings, page, account, pending: resume ? pending : null,
    });
    if (!ids.length) return [];
    const manualScope = { page, account, ids, settings, candidateCount: candidates.size,
      resumedFrom: resume ? previous.collectionRunId : undefined };
    await localExecutionStore.updateById(runId, { manualScope, targetIds: ids, itemsPlanned: ids.length });
    return ids.map(id => candidates.get(id));
  }
  const pickedIds = settings.pickedIds?.length ? (resume ? pending : settings.pickedIds) : undefined;
  return { ...settings, pickedIds, selectTargets };
}
