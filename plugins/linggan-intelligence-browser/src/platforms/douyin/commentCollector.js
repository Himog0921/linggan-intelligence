import { activeModal } from './noteDetail.js';
import { repairReplies } from '../../shared/replyCoverage.js';
import { BATCH_CONFIG } from '../../shared/constants.js';
import { parseCount, randomDelay } from '../../shared/utils.js';
import { localNoteId } from '../../shared/targetIdentity.js';
import { confirmsEmptyComments, hasVisibleCommentListEnd, openCommentTab, readVisibleComments, visibleCommentLists, waitForCommentPictures, walkVisibleComments } from './visibleComments.js';
import { commentStore } from '../../db/commentStore.js';
import { mediaAssetStore } from '../../db/mediaAssetStore.js';
import { localExecutionStore } from '../../linggan/localExecutionStore.js';
import { noteStore } from '../../db/noteStore.js';
import { isNoteSeed } from '../../db/recordNormalization.js';
import { collectDouyinVideo, collectDouyinVideoById, collectDouyinVideoByAweme, readDouyinVideoCommentCount } from './videoCollector.js';
import { detectDouyinPageType, isStrictDouyinDetailPage, extractDouyinContentId } from './pageDetector.js';
import {
  fetchCommentListPage,
  fetchReplyListPage,
  mapDouyinCommentRecord,
  reportedReplyCount,
} from './commentApi.js';
import {
  buildCommentImageRecordKey,
  buildCommentImageAssets,
  countCommentImageAssets,
  fetchImageBlob,
  inferImageExt,
  downloadBlob,
} from './commentMedia.js';
import { commentSample } from '../../db/observations.js';
import { buildDouyinSingleCommentRunPatch, summarizeDouyinComments } from './commentTaskSupport.js';
import { createLocalExecutionHeartbeatReporter } from '../../linggan/localExecutionSupport.js';
import {
  createDouyinSecurityChallengeError,
  detectDouyinSecurityChallenge,
  hasDouyinLoginPrompt,
  isDouyinSecurityChallengeError,
  pauseForDouyinSecurityChallenge,
} from './securityChallenge.js';
import JSZip from 'jszip';
import { mediaFilename } from '../../content/mediaDownloadUtils.js';

const reportHeartbeat = createLocalExecutionHeartbeatReporter({ localExecutionStore });

function sanitizeFileSegment(value = '', fallback = 'douyin') {
  const normalized = String(value || '')
    .trim()
    .replace(/[\\/:*?"<>|\u0000-\u001F]/g, '_')
    .replace(/\s+/g, '_')
    .slice(0, 30);
  return normalized || fallback;
}

function buildCommentImagePackageBase(note = {}) {
  const keyword = sanitizeFileSegment(note?.searchKeyword || '', '');
  const contentId = sanitizeFileSegment(note?.platformContentId || note?.noteId || 'douyin');
  return keyword ? `${keyword}_${contentId}` : contentId;
}

async function resolveCurrentDouyinNote({ collectionRunId = '', triggerSource } = {}) {
  // 视频详情页：URL 里已有 video ID，直接走轻量路径，不做 DOM 探测
  const videoId = extractDouyinContentId(window.location.href);
  console.log('[灵感爆爆爆] resolveCurrentDouyinNote: videoId =', videoId || '(空)');
  if (videoId && window.location.pathname.startsWith('/video/') && !new URLSearchParams(location.search).has('modal_id')) {
    if (triggerSource === 'manual') {
      const saved = await noteStore.getById(localNoteId(videoId, 'douyin'));
      const comments = readDouyinVideoCommentCount(videoId);
      if (saved && !isNoteSeed(saved) && comments != null) return { ...saved, comments };
    }
    console.log('[灵感爆爆爆] 尝试轻量路径: collectDouyinVideoById...');
    const idResult = await collectDouyinVideoById(videoId, {
      triggerSource: 'comment_collect',
      collectionRunId,
    });
    console.log('[灵感爆爆爆] collectDouyinVideoById 结果: ok =', idResult?.ok, ', hasData =', !!idResult?.data);
    if (idResult?.ok && idResult?.data) return idResult.data;
  }
  // 降级：走完整的 DOM + API 采集
  console.log('[灵感爆爆爆] 降级到完整 DOM 采集: collectDouyinVideo...');
  const videoResult = await collectDouyinVideo({
    triggerSource: 'comment_collect',
    collectionRunId,
  });
  console.log('[灵感爆爆爆] collectDouyinVideo 结果: ok =', videoResult?.ok, ', hasData =', !!videoResult?.data);
  if (!videoResult?.ok || !videoResult?.data) {
    throw new Error(videoResult?.error || '未能定位当前抖音视频');
  }
  return videoResult.data;
}

async function createSingleCommentRun({
  taskType = 'singleComments',
  triggerSource = 'manual',
  config = {},
  meta = {},
} = {}) {
  const page = detectDouyinPageType();
  return localExecutionStore.createRun({
    platform: 'douyin',
    taskType,
    pageType: page?.type || 'unknown',
    triggerSource,
    config,
    meta,
  });
}

async function collectDouyinCommentsForNote(note, {
  maxTotal = 0,
  maxSubComments = BATCH_CONFIG.maxSubComments,
  sortMode = 'hot',
  collectionRunId = '',
  persistComments = true,
  observationSource = 'manual',
  persistImageAssets = true,
  scanImages = true,
  allowVisible = false,
  repairRoot = '',
  progressLabel = '已采集',
  onProgress = null,
  onSecurityPause = null,
  shouldStop = () => false,
  waitIfPaused = async () => {},
} = {}) {
  const awemeId = String(note.platformContentId || '').trim();
  if (!awemeId) {
    throw new Error('未能解析当前视频 ID');
  }

  let visibleOnly = false;
  let duplicates = 0;
  const allComments = [];
  let savedCount = 0;
  let interruption = null;

  async function savePage() {
    if (!persistComments || savedCount === allComments.length) return;
    await commentStore.bulkUpsert(allComments.slice(savedCount));
    savedCount = allComments.length;
  }
  const imageComments = [];
  const imageRawComments = [];
  const seenIds = new Set();
  const seenImageCommentIds = new Set();
  let positionIndex = 0;
  let scannedImages = 0;
  const MAX_REPLY_DEPTH = 3;
  const MAX_EMPTY_PAGES = 2;

  function nextPage(page, cursor, emptyRounds) {
    if (page.hasMore === false) return false;
    if (page.hasMore !== true) interruption = 'pagination_unknown';
    else if (page.cursor == null || page.cursor === cursor) interruption = 'cursor_stalled';
    else if (emptyRounds >= MAX_EMPTY_PAGES) interruption = 'no_new_comments';
    return !interruption;
  }

  function trackCommentImages(commentRecord, rawComment) {
    if (!scanImages) return;
    const imageCount = countCommentImageAssets([commentRecord], [rawComment]);
    if (imageCount === 0) return;
    const imageCommentKey = buildCommentImageRecordKey(commentRecord, rawComment);
    if (!imageCommentKey || seenImageCommentIds.has(imageCommentKey)) return;
    seenImageCommentIds.add(imageCommentKey);
    imageComments.push(commentRecord);
    imageRawComments.push(rawComment);
    scannedImages += imageCount;
  }

  async function handleSecurityChallenge(error) {
    const pauseResult = await pauseForDouyinSecurityChallenge(error, {
      current: allComments.length,
      total: maxTotal,
      scannedImages: scanImages ? scannedImages : 0,
      onPause: onSecurityPause,
      waitIfPaused,
      shouldStop,
    });
    if (pauseResult.handled) {
      onProgress?.({
        status: 'paused',
        taskState: 'paused',
        current: allComments.length,
        scannedImages,
        message: pauseResult.message,
      });
    }
    return pauseResult;
  }

  // Recursive reply collector supporting level 2+
  async function collectReplies(parentCommentId, rootCommentId, currentLevel, rawParentComment) {
    if (currentLevel > MAX_REPLY_DEPTH || shouldStop()) return;

    if (!(reportedReplyCount(rawParentComment) > 0)) return;
    let replyCursor = 0;
    let replyHasMore = true;
    let replyCollected = 0;
    let emptyRounds = 0;

    while (replyHasMore && !shouldStop()) {
      await waitIfPaused();
      if (shouldStop()) break;
      if (detectDouyinSecurityChallenge()) {
        const pauseResult = await handleSecurityChallenge(
          createDouyinSecurityChallengeError({ reason: 'dom_signal' }),
        );
        if (pauseResult.handled) {
          if (pauseResult.stopped) break;
          continue;
        }
        throw createDouyinSecurityChallengeError({ reason: 'dom_signal' });
      }
      if (allowVisible && hasDouyinLoginPrompt()) {
        interruption = 'access_denied';
        break;
      }
      if (maxSubComments > 0 && replyCollected >= maxSubComments) break;
      if (maxTotal > 0 && allComments.length >= maxTotal) break;

      let replyPage;
      try {
        replyPage = await fetchReplyListPage(awemeId, parentCommentId, {
          cursor: replyCursor,
          count: Math.min(20, maxSubComments > 0 ? Math.max(1, maxSubComments - replyCollected) : 20),
        });
      } catch (error) {
        const pauseResult = await handleSecurityChallenge(error);
        if (pauseResult.handled) {
          if (pauseResult.stopped) break;
          continue;
        }
        if (isDouyinSecurityChallengeError(error)) throw error;
        interruption = error.code === 'access_denied' ? 'access_denied' : 'reply_page_failed';
        return;
      }

      if (!Array.isArray(replyPage.comments)) {
        interruption = 'reply_page_failed';
        return;
      }
      const replies = replyPage.comments;

      let newRepliesThisRound = 0;
      for (const rawReply of replies) {
        await waitIfPaused();
        if (shouldStop()) break;
        if (maxSubComments > 0 && replyCollected >= maxSubComments) break;
        if (maxTotal > 0 && allComments.length >= maxTotal) break;

        const replyRecord = mapDouyinCommentRecord(rawReply, note, {
          parseCount,
          parentCommentId,
          rootCommentId,
          level: currentLevel,
          sortMode,
          positionIndex: ++positionIndex,
          collectionRunId,
        });

        if (!replyRecord.commentId) {
          replyRecord.commentId = `dy_fb_${awemeId}_${positionIndex}`;
          replyRecord.dataQuality = 'degraded';
          replyRecord.qualityReason = 'synthetic_comment_id';
        }

        trackCommentImages(replyRecord, rawReply);
        if (seenIds.has(replyRecord.commentId)) { duplicates++; continue; }
        seenIds.add(replyRecord.commentId);
        allComments.push(replyRecord);
        replyCollected += 1;
        newRepliesThisRound += 1;

        if (!interruption && replyRecord.qualityReason !== 'synthetic_comment_id') {
          await collectReplies(replyRecord.commentId, rootCommentId, currentLevel + 1, rawReply);
        }
      }

      await savePage();
      if (interruption) return;
      if (maxTotal && allComments.length >= maxTotal) return;
      emptyRounds = newRepliesThisRound ? 0 : emptyRounds + 1;
      replyHasMore = nextPage(replyPage, replyCursor, emptyRounds);
      if (!replyHasMore || (maxSubComments && replyCollected >= maxSubComments)) break;
      replyCursor = replyPage.cursor;
      await randomDelay(180, 320);
    }
  }

  // Single sort-mode pass over parent comments
  async function collectParentPass(currentSortMode) {
    let cursor = 0;
    let hasMore = true;
    let emptyPages = 0;

    while (hasMore && !shouldStop()) {
      await waitIfPaused();
      if (shouldStop()) break;
      if (detectDouyinSecurityChallenge()) {
        const pauseResult = await handleSecurityChallenge(
          createDouyinSecurityChallengeError({ reason: 'dom_signal' }),
        );
        if (pauseResult.handled) {
          if (pauseResult.stopped) break;
          continue;
        }
        throw createDouyinSecurityChallengeError({ reason: 'dom_signal' });
      }
      if (allowVisible && hasDouyinLoginPrompt()) {
        interruption = 'access_denied';
        break;
      }
      if (maxTotal > 0 && allComments.length >= maxTotal) break;

      let page;
      try {
        page = await fetchCommentListPage(awemeId, {
          cursor,
          count: Math.min(20, maxTotal > 0 ? Math.max(1, maxTotal - allComments.length) : 20),
          sortMode: currentSortMode,
        });
      } catch (error) {
        const pauseResult = await handleSecurityChallenge(error);
        if (pauseResult.handled) {
          if (pauseResult.stopped) break;
          continue;
        }
        if (!allComments.length || isDouyinSecurityChallengeError(error)) throw error;
        interruption = error.code === 'access_denied' ? 'access_denied' : 'comment_page_failed';
        return;
      }

      if (!Array.isArray(page.comments)) {
        if (!allComments.length) throw new SyntaxError('未读取到评论列表');
        interruption = 'comment_page_failed';
        return;
      }
      const parents = page.comments;
      console.log(`[灵感爆爆爆] 评论翻页(${currentSortMode}): cursor=${cursor}, 本页 ${parents.length} 条, hasMore=${page.hasMore}, 累计 ${allComments.length} 条`);

      let newThisPage = 0;
      for (const rawParent of parents) {
        await waitIfPaused();
        if (shouldStop()) break;
        const parentRecord = mapDouyinCommentRecord(rawParent, note, {
          parseCount,
          parentCommentId: '',
          rootCommentId: '',
          level: 1,
          sortMode: currentSortMode,
          positionIndex: ++positionIndex,
          collectionRunId,
        });

        if (!parentRecord.commentId) {
          parentRecord.commentId = `dy_fb_${awemeId}_${positionIndex}`;
          parentRecord.dataQuality = 'degraded';
          parentRecord.qualityReason = 'synthetic_comment_id';
        }

        trackCommentImages(parentRecord, rawParent);
        if (seenIds.has(parentRecord.commentId)) { duplicates++; continue; }
        seenIds.add(parentRecord.commentId);
        allComments.push(parentRecord);
        newThisPage += 1;

        if (!interruption && parentRecord.qualityReason !== 'synthetic_comment_id') {
          await collectReplies(parentRecord.commentId, parentRecord.commentId, 2, rawParent);
        }

        const progressMessage = scanImages
          ? `${progressLabel} ${allComments.length} 条评论，发现 ${scannedImages} 张图片${maxTotal > 0 ? `（上限 ${maxTotal}）` : ''}`
          : `${progressLabel} ${allComments.length} 条评论${maxTotal > 0 ? `（上限 ${maxTotal}）` : ''}`;
        onProgress?.({
          status: 'collecting',
          current: allComments.length,
          scannedImages,
          message: progressMessage,
        });
        void reportHeartbeat.report(collectionRunId, {
          taskState: shouldStop() ? 'stopping' : 'running',
          stage: 'collecting',
          current: allComments.length,
          total: maxTotal,
          message: progressMessage,
        }).catch(() => {});

        if (maxTotal > 0 && allComments.length >= maxTotal) break;
        if (!interruption) await randomDelay(140, 260);
      }

      await savePage();
      if (interruption) return;
      if (maxTotal && allComments.length >= maxTotal) break;
      emptyPages = newThisPage ? 0 : emptyPages + 1;
      hasMore = nextPage(page, cursor, emptyPages);
      if (!hasMore) break;
      cursor = page.cursor;
      await randomDelay(220, 360);
    }
  }

  const modal = allowVisible && new URLSearchParams(window.location.search).has('modal_id');
  const scope = modal ? activeModal(awemeId) : (allowVisible ? document : null);
  const onManualDetail = () => allowVisible && !shouldStop() && scope
    && (modal ? scope === activeModal(awemeId) : isStrictDouyinDetailPage())
    && extractDouyinContentId(window.location.href) === awemeId
    && !detectDouyinSecurityChallenge() && !hasDouyinLoginPrompt();
  const pageConfirmsEmpty = () => (note.comments == null || note.comments === 0)
    && onManualDetail() && confirmsEmptyComments(scope);
  if (onManualDetail() && openCommentTab(scope)) {
    onProgress?.({ current: 0, message: '正在加载作品评论…' });
    for (let attempt = 0; attempt < 25; attempt += 1) {
      await waitIfPaused();
      if (!onManualDetail() || pageConfirmsEmpty() || visibleCommentLists(scope).some(list => list.querySelector('[data-e2e="comment-item"]'))) break;
      await new Promise(resolve => setTimeout(resolve, 100));
    }
  }
  const visible = async () => {
    if (!onManualDetail()) return [];
    const lists = visibleCommentLists(scope);
    if (lists.length !== 1) return [];
    await waitForCommentPictures(lists[0], { maxTotal, active: onManualDetail, waitIfPaused });
    return onManualDetail() && lists[0].isConnected
      ? readVisibleComments(lists[0], note, { maxTotal, maxSubComments, collectionRunId }) : [];
  };
  if (repairRoot) {
    return repairReplies(commentStore, note.noteId, repairRoot, async known => {
      if (!onManualDetail()) return '作品已切换或页面受限';
      const lists = visibleCommentLists(scope);
      if (lists.length !== 1) return '请先打开评论区';
      await walkVisibleComments(lists[0], note, {
        // The walker includes the root in its row budget. The repair limit counts replies only.
        scope, selectedRoots: new Set([repairRoot]), known, maxTotal: maxTotal ? maxTotal + 1 : 0, collectionRunId,
        active: onManualDetail, waitIfPaused, flush: savePage,
        append(rows) {
          allComments.push(...rows.map(item => item.record));
          return allComments.length;
        },
      });
      await savePage();
      if (!onManualDetail()) return '已停止或作品已切换';
      return allComments.length ? '' : '请滚动到该主评后重试';
    }, shouldStop);
  }
  // Batch details have no active comment sidebar. Only trust a reported numeric zero.
  const confirmedEmpty = allowVisible ? pageConfirmsEmpty() : note.comments === 0;
  let rows = maxTotal > 0 && maxSubComments > 0 ? await visible() : [];
  const visibleTarget = note.comments > 0 ? Math.min(maxTotal, note.comments) : maxTotal;
  const visibleSampleReady = rows.length > 0 && (rows.length >= visibleTarget
    || (onManualDetail() && hasVisibleCommentListEnd(scope)));
  // A manual sample needs no extra request if its rendered list already satisfies the sample.
  // Keep the visible-only receipt even when the display count happens to match.
  if (!confirmedEmpty && !visibleSampleReady) {
    try {
      await collectParentPass(sortMode);
      rows = [];
    } catch (error) {
      if (!(error instanceof SyntaxError) || allComments.length || shouldStop()) throw error;
      rows = await visible();
      if (!rows.length) throw error;
    }
  }
  const altSortMode = sortMode === 'latest' ? 'hot' : 'latest';
  // Supplemental sorting is useful only while coverage is incomplete. A
  // duplicate-only page in that sort must not undo a verified first pass.
  const firstPassComplete = allComments.length > 0 && allComments.length === note.comments
    && !summarizeDouyinComments(allComments, {
      collectionRunId, note, maxTotal, visibleOnly, confirmedEmpty, interruption, stopped: shouldStop(),
    }).partial;
  if (!firstPassComplete && !confirmedEmpty && !rows.length && !interruption
      && !shouldStop() && (!maxTotal || allComments.length < maxTotal)) {
    console.log(`[灵感爆爆爆] 开始第二轮(${altSortMode})补充采集，当前已采 ${allComments.length} 条`);
    await collectParentPass(altSortMode);
    console.log(`[灵感爆爆爆] 第二轮完成，总计 ${allComments.length} 条`);
  }

  if (!confirmedEmpty && !rows.length && !interruption && (!maxTotal || allComments.length < maxTotal)) {
    rows = await visible();
  }
  if (allowVisible && !shouldStop() && extractDouyinContentId(window.location.href) !== awemeId) {
    interruption = 'target_changed';
    rows = [];
  }
  if (rows.length) {
    visibleOnly = !allComments.length;
    const apiCount = allComments.length;
    const supplements = [];
    function append(pageRows) {
      for (const { record, raw } of pageRows) {
        if (maxTotal && allComments.length >= maxTotal) break;
        if (seenIds.has(record.commentId)) {
          duplicates++;
          if (apiCount && persistComments) supplements.push(record);
          continue;
        }
        if (record.level > 1 && !seenIds.has(record.rootCommentId)) continue;
        seenIds.add(record.commentId);
        record.positionIndex = allComments.length + 1;
        trackCommentImages(record, raw);
        allComments.push(record);
      }
      onProgress?.({ current: allComments.length, scannedImages,
        message: `已读取页面评论 ${allComments.length} 条` });
      return allComments.length;
    }
    if (maxSubComments === 0 && onManualDetail()) {
      const [list] = visibleCommentLists(scope);
      if (list) await walkVisibleComments(list, note, {
        scope, maxTotal, collectionRunId, active: onManualDetail, waitIfPaused, append, flush: savePage,
      });
    } else if (!shouldStop()) {
      append(rows);
    }
    if (supplements.length) await commentStore.bulkUpsert(supplements);
    if (apiCount && allComments.length > apiCount) visibleOnly = true;
  }
  await savePage();
  const observation = summarizeDouyinComments(allComments, {
    collectionRunId, note, maxTotal, visibleOnly, confirmedEmpty, interruption, stopped: shouldStop(),
  });
  observation.duplicates = duplicates;
  if (persistComments) {
    await commentStore.observe({
      platform: 'douyin', noteId: note.noteId, collectionRunId, origin: observationSource,
      limit: maxTotal, depth: maxSubComments, sort: visibleOnly && !confirmedEmpty ? 'visible' : sortMode,
      pageCount: observation.pageCommentCount,
      partial: observation.partial, stopReason: observation.stopReason, rows: commentSample(allComments),
    });
    await noteStore.updateById(note.noteId, { commentObservation: observation, ...(confirmedEmpty ? { comments: 0 } : {}) });
  }

  const imageAssets = buildCommentImageAssets(imageComments, imageRawComments, { collectionRunId });
  scannedImages = imageAssets.length;
  if (persistImageAssets && imageAssets.length > 0) {
    await mediaAssetStore.bulkUpsert(imageAssets);
  }

  return {
    stopped: shouldStop(),
    total: allComments.length,
    visibleOnly,
    observation,
    collectionReceipt: observation.collectionReceipt,
    stopReason: observation.stopReason,
    comments: allComments,
    imageAssets,
    scannedImages,
    note,
  };
}

export async function collectDouyinComments({
  repairRoot = '',
  expectedContentId = '',
  maxTotal = 0,
  maxSubComments = BATCH_CONFIG.maxSubComments,
  sortMode = 'hot',
  collectionRunId = '',
  manageCollectionRun = true,
  triggerSource = 'manual',
  onProgress = null,
  onSecurityPause = null,
  shouldStop = () => false,
  waitIfPaused = async () => {},
} = {}) {
  console.log('[灵感爆爆爆] collectDouyinComments: 开始');
  let run = null;
  let note = null;
  try {
    console.log('[灵感爆爆爆] collectDouyinComments: 开始定位当前视频...');
    if (triggerSource === 'manual' && hasDouyinLoginPrompt()) {
      throw Object.assign(new Error('抖音显示登录提示。'), { code: 'access_denied' });
    }
    note = await resolveCurrentDouyinNote({ collectionRunId, triggerSource });
    if (expectedContentId && (String(note.platformContentId || '') !== expectedContentId
        || extractDouyinContentId(window.location.href) !== expectedContentId)) {
      throw new Error('作品已切换，请在目标评论区重新采集。');
    }
    console.log('[灵感爆爆爆] collectDouyinComments: 视频定位完成, title =', (note?.title || '').slice(0, 30));
    if (!collectionRunId && manageCollectionRun) {
      run = await createSingleCommentRun({
        taskType: 'singleComments',
        triggerSource,
        config: {
          maxTotal,
          maxSubComments,
          sortMode,
        },
        meta: {
          contentId: note?.contentId || '',
          platformContentId: note?.platformContentId || '',
          noteId: note?.noteId || '',
        },
      });
      collectionRunId = run.collectionRunId;
    }
    if (collectionRunId && note) {
      note = {
        ...note,
        collectionRunId,
      };
      await noteStore.upsert(note);
    }

    const result = await collectDouyinCommentsForNote(note, {
      allowVisible: triggerSource === 'manual',
      observationSource: triggerSource === 'scheduled' ? 'scheduled' : 'manual',
      repairRoot,
      maxTotal,
      maxSubComments,
      sortMode,
      collectionRunId,
      persistComments: true,
      persistImageAssets: false,
      scanImages: false,
      progressLabel: '已采集',
      onProgress,
      onSecurityPause,
      shouldStop,
      waitIfPaused,
    });

    if (run) {
      const denied = result.stopReason === 'access_denied';
      const patch = buildDouyinSingleCommentRunPatch({
        stopped: result.stopped || denied,
        totalComments: result.total || 0,
        observation: result.observation,
        note,
      });
      if (denied) patch.stopReason = 'access_denied';
      if (result.stopped || denied) await localExecutionStore.markStopped(run.collectionRunId, patch);
      else await localExecutionStore.markDone(run.collectionRunId, patch);
    }

    return {
      ...result,
      collectionRunId: collectionRunId || '',
    };
  } catch (err) {
    if (run && err?.code === 'access_denied') {
      await localExecutionStore.markStopped(run.collectionRunId, {
        stopReason: 'access_denied', itemsPlanned: 1, itemsSucceeded: 0, itemsFailed: 0,
        totalComments: null, targetIds: [note?.platformContentId].filter(Boolean),
      });
    } else if (run) {
      await localExecutionStore.markFailed(run.collectionRunId, err, {
        itemsPlanned: 1,
        itemsSucceeded: 0,
        itemsFailed: 1,
        totalComments: null,
        contentId: note?.contentId || '',
        targetIds: [note?.platformContentId || ''].filter(Boolean),
      });
    }
    throw err;
  }
}

export async function collectDouyinCommentsByVideoId(videoId, {
  note = null,
  aweme = null,
  url = '',
  titleHint = '',
  triggerSource = 'batch_profile_comment',
  observationSource = 'manual',
  collectionRunId = '',
  batchSelectionMode = '',
  batchRank = 0,
  batchLikesSnapshot = 0,
  searchKeyword = '',
  searchPageUrl = '',
  maxTotal = 0,
  maxSubComments = BATCH_CONFIG.maxSubComments,
  sortMode = 'hot',
  onProgress = null,
  onSecurityPause = null,
  shouldStop = () => false,
  waitIfPaused = async () => {},
} = {}) {
  let targetNote = note;
  if (!targetNote?.platformContentId) {
    const videoResult = aweme
      ? await collectDouyinVideoByAweme(aweme, {
          url,
          titleHint,
          triggerSource,
          collectionRunId,
          batchSelectionMode,
          batchRank,
          batchLikesSnapshot,
          searchKeyword,
          searchPageUrl,
        })
      : await collectDouyinVideoById(videoId, {
          url,
          titleHint,
          triggerSource,
          collectionRunId,
          batchSelectionMode,
          batchRank,
          batchLikesSnapshot,
          searchKeyword,
          searchPageUrl,
        });
    if (!videoResult?.ok || !videoResult?.data) {
      throw new Error(videoResult?.error || '未能定位目标视频');
    }
    targetNote = videoResult.data;
  }

  return collectDouyinCommentsForNote(targetNote, {
    observationSource,
    maxTotal,
    maxSubComments,
    sortMode,
    collectionRunId,
    persistComments: true,
    persistImageAssets: true,
    progressLabel: '已采集',
    onProgress,
    onSecurityPause,
    shouldStop,
    waitIfPaused,
  });
}

export async function downloadDouyinCommentImages({
  maxTotal = 0,
  maxSubComments = BATCH_CONFIG.maxSubComments,
  collectionRunId = '',
  onProgress = null,
  onSecurityPause = null,
  shouldStop = () => false,
  waitIfPaused = async () => {},
} = {}) {
  console.log('[灵感爆爆爆] downloadDouyinCommentImages: 开始');
  if (!isStrictDouyinDetailPage() && !activeModal(extractDouyinContentId(window.location.href))) {
    throw new Error('请先进入抖音视频详情页，再下载评论图片区');
  }
  let run = null;
  let result = null;
  let note = null;
  try {
    if (!collectionRunId) {
      run = await createSingleCommentRun({
        taskType: 'commentImageDownload',
        triggerSource: 'manual',
        config: {
          maxTotal,
          maxSubComments,
        },
      });
      collectionRunId = run.collectionRunId;
    }

    console.log('[灵感爆爆爆] downloadDouyinCommentImages: 开始定位视频...');
    note = await resolveCurrentDouyinNote();
    console.log('[灵感爆爆爆] downloadDouyinCommentImages: 视频定位完成, 开始采集评论...');
    result = await collectDouyinCommentsForNote(note, {
      allowVisible: true,
      maxTotal,
      maxSubComments,
      sortMode: 'hot',
      collectionRunId,
      persistComments: false,
      persistImageAssets: true,
      progressLabel: '已扫描',
      onSecurityPause,
      shouldStop,
      waitIfPaused,
      onProgress: (payload) => onProgress?.({
        phase: 'collect',
        current: payload.current || 0,
        total: 0,
        scannedImages: payload.scannedImages || 0,
        message: payload.message || `正在扫描评论区图片，已发现 ${payload.scannedImages || 0} 张...`,
      }),
    });

    const imageAssets = Array.isArray(result.imageAssets) ? result.imageAssets : [];
    const totalImages = imageAssets.length;
    const discoveredImages = totalImages;
    if (imageAssets.length === 0) {
      const stoppedWithoutImages = result.stopped;
      if (run) {
        const finalize = stoppedWithoutImages ? localExecutionStore.markStopped : localExecutionStore.markDone;
        await finalize.call(localExecutionStore, run.collectionRunId, {
          itemsPlanned: 0,
          itemsSucceeded: 0,
          itemsFailed: 0,
          totalComments: result.total || 0,
          totalImages: 0,
          scannedImages: result.scannedImages || 0,
          contentId: result.note?.contentId || '',
          targetIds: [result.note?.platformContentId || ''].filter(Boolean),
          noImages: true,
        });
      }
      return {
        observation: result.observation,
        success: result.stopReason === 'confirmed_empty',
        total: 0,
        downloaded: 0,
        failed: 0,
        hdCount: 0,
        scannedImages: result.scannedImages || 0,
        collectionRunId: collectionRunId || '',
        stopped: stoppedWithoutImages,
        message: stoppedWithoutImages ? '已停止扫描，未发现可下载图片'
          : result.stopReason === 'confirmed_empty' ? '当前作品暂无评论，无需下载图片'
          : result.visibleOnly ? '已加载的评论中未发现图片' : '未发现评论区图片',
      };
    }

    const zip = new JSZip();
    let success = 0;
    let failed = 0;
    let hdCount = 0;
    let sdCount = 0;
    const finalAssets = [];
    const zipEntries = new Array(imageAssets.length).fill(null);
    const stopRequestedDuringScan = Boolean(result.stopped);
    let stoppedDuringDownload = false;
    let nextIndex = 0;
    let completed = 0;
    const workerCount = Math.max(1, Math.min(4, imageAssets.length));

    onProgress?.({
      phase: 'download',
      current: 0,
        total: imageAssets.length,
      scannedImages: discoveredImages,
      message: `已发现 ${discoveredImages} 张图片，准备打包 0/${imageAssets.length}`,
      success,
      failed,
      hdCount,
    });
    void reportHeartbeat.report(collectionRunId, {
      taskState: 'running',
      stage: 'downloading',
      current: 0,
      total: imageAssets.length,
      message: `已发现 ${discoveredImages} 张图片，准备打包 0/${imageAssets.length}`,
    }).catch(() => {});

    async function worker() {
      while (true) {
        await waitIfPaused();
        const currentIndex = nextIndex;
        nextIndex += 1;
        if (currentIndex >= imageAssets.length) return;
        if (!stopRequestedDuringScan && shouldStop()) {
          stoppedDuringDownload = true;
          return;
        }
        const asset = { ...imageAssets[currentIndex], sequence: currentIndex + 1 };
        const fetched = await fetchImageBlob(asset.candidateUrls || [asset.url]);
        if (!fetched.success) {
          failed += 1;
          finalAssets.push({
            ...asset,
            downloadStatus: '失败', failureReason: '未能读取图片，请重新打开作品',
            quality: asset.quality || 'unknown',
            lastResolvedAt: Date.now(),
          });
        } else {
          const ext = inferImageExt(fetched.candidate, 'jpg');
          zipEntries[currentIndex] = {
            filename: `评论图片_${String(currentIndex + 1).padStart(3, '0')}.${ext}`,
            blob: fetched.blob,
          };
          success += 1;
          const quality = fetched.candidateIndex === 0 ? 'HD' : 'SD';
          if (quality === 'HD') hdCount += 1;
          else sdCount += 1;
          finalAssets.push({
            ...asset,
            url: fetched.candidate || asset.url,
            quality,
            downloadStatus: '已打包', byteLength: fetched.blob.size, mimeType: fetched.blob.type,
            filename: mediaFilename(zipEntries[currentIndex].filename, fetched.blob.type),
            lastResolvedAt: Date.now(),
          });
        }
        completed += 1;
        onProgress?.({
          phase: 'download',
          current: completed,
          total: imageAssets.length,
          scannedImages: discoveredImages,
          message: stoppedDuringDownload
            ? `停止中，正在打包已发现图片 ${completed}/${imageAssets.length}`
            : `已发现 ${discoveredImages} 张图片，正在下载 ${completed}/${imageAssets.length}`,
          success,
          failed,
          hdCount,
        });
        void reportHeartbeat.report(collectionRunId, {
          taskState: stoppedDuringDownload ? 'stopping' : 'running',
          stage: 'downloading',
          current: completed,
          total: imageAssets.length,
          message: stoppedDuringDownload
            ? `停止中，正在打包已发现图片 ${completed}/${imageAssets.length}`
            : `已发现 ${discoveredImages} 张图片，正在下载 ${completed}/${imageAssets.length}`,
        }).catch(() => {});
      }
    }

    await Promise.all(Array.from({ length: workerCount }, () => worker()));

    const stopped = stopRequestedDuringScan || stoppedDuringDownload || shouldStop();

    zipEntries.forEach((entry) => {
      if (!entry) return;
      zip.file(mediaFilename(entry.filename, entry.blob.type), entry.blob);
    });

    if (finalAssets.length > 0) {
      await mediaAssetStore.bulkUpsert(finalAssets);
    }

    if (success === 0 && stopped) {
      if (run) {
        await localExecutionStore.markStopped(run.collectionRunId, {
          itemsPlanned: imageAssets.length,
          itemsSucceeded: 0,
          itemsFailed: failed,
          totalComments: result.total || 0,
          totalImages: imageAssets.length,
          scannedImages: result.scannedImages || imageAssets.length,
          hdCount,
          sdCount,
          contentId: result.note?.contentId || '',
          targetIds: [result.note?.platformContentId || ''].filter(Boolean),
        });
      }
      return {
        observation: result.observation,
        success: true,
        stopped: true,
        total: imageAssets.length,
        downloaded: 0,
        failed,
        hdCount,
        sdCount,
        scannedImages: result.scannedImages || imageAssets.length,
        note: result.note,
        collectionRunId: collectionRunId || '',
        message: '已停止打包，未成功获取任何图片',
      };
    }

    if (success === 0) {
      if (run) {
        await localExecutionStore.markStopped(run.collectionRunId, {
          itemsPlanned: totalImages,
          itemsSucceeded: 0,
          itemsFailed: failed,
          totalComments: result.total || 0,
          totalImages,
          scannedImages: result.scannedImages || totalImages,
          hdCount: 0,
          sdCount,
          contentId: result.note?.contentId || '',
          targetIds: [result.note?.platformContentId || ''].filter(Boolean),
        });
      }
      return {
        observation: result.observation,
        success: false,
        stopped: true,
        total: totalImages,
        downloaded: 0,
        failed,
        hdCount: 0,
        sdCount,
        scannedImages: result.scannedImages || totalImages,
        note: result.note,
        collectionRunId: collectionRunId || '',
        message: stopped
          ? `已停止扫描，已发现 ${totalImages} 张图片，但未完成任何图片下载`
          : '评论图片区下载失败，未成功下载任何图片',
      };
    }

    const blob = await zip.generateAsync({
      type: 'blob',
      compression: 'STORE',
    });
    const packageBase = buildCommentImagePackageBase(result.note);
    const zipName = `灵感爆爆爆_抖音评论图片区_${packageBase}_${Date.now()}.zip`;
    await downloadBlob(blob, zipName);
    await mediaAssetStore.bulkUpsert(finalAssets.filter(asset => asset.downloadStatus === '已打包')
      .map(asset => ({ ...asset, archive: zipName, downloadStatus: '已提交' })));

    if (run) {
      const finalize = stopped ? localExecutionStore.markStopped : localExecutionStore.markDone;
      await finalize.call(localExecutionStore, run.collectionRunId, {
        itemsPlanned: totalImages,
        itemsSucceeded: success,
        itemsFailed: failed,
        totalComments: result.total || 0,
        totalImages,
        scannedImages: result.scannedImages || totalImages,
        hdCount,
        sdCount,
        contentId: result.note?.contentId || '',
        targetIds: [result.note?.platformContentId || ''].filter(Boolean),
        zipName,
      });
    }

    return {
      observation: result.observation,
      success: true,
      stopped,
      total: totalImages,
      downloaded: success,
      failed,
      hdCount,
      sdCount,
      scannedImages: result.scannedImages || totalImages,
      note: result.note,
      collectionRunId: collectionRunId || '',
      zipName,
      message: stopped
        ? `已停止扫描，已打包 ${success}/${totalImages} 张已发现图片`
        : '',
    };
  } catch (err) {
    if (run) {
      await localExecutionStore.markFailed(run.collectionRunId, err, {
        itemsPlanned: 0,
        itemsSucceeded: 0,
        itemsFailed: 0,
        totalComments: result?.total || 0,
        contentId: note?.contentId || result?.note?.contentId || '',
        targetIds: [note?.platformContentId || result?.note?.platformContentId || ''].filter(Boolean),
      });
    }
    throw err;
  }
}
