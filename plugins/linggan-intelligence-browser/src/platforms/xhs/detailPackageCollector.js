import { detailDelivery, detailRecordFields } from '../../shared/detailDelivery.js';
import { commentLanes } from '../../shared/commentDelivery.js';
import { noteStore } from '../../db/noteStore.js';
import { emitCollectorReceipt } from '../../runtime/collectorReceiptSink.js';
import { collectComments } from './commentCollector.js';
import { buildXhsDetailCaptureReceipt, normalizeXhsDetailCommentLimit } from './captureReceipt.js';
import { collectNote } from './noteCollector.js';

export function aggregateCommentAndReplyDelivery(commentDelivery = {}) {
  const comments = String(commentDelivery?.delivery || 'unknown');
  const replies = String(commentDelivery?.replies?.delivery || '');
  if (!replies || replies === 'not_applicable') return comments;
  if (comments === 'rejected' || comments === 'terminal' || replies === 'rejected' || replies === 'terminal') {
    return 'terminal';
  }
  if (comments === 'acknowledged' && replies === 'acknowledged') return 'acknowledged';
  return 'pending';
}

export { commentLanes as separateCommentAndReplyDelivery };

export async function attemptDetailLaneDelivery(lane, deliver) {
  try {
    return await deliver();
  } catch (error) {
    return {
      delivery: 'rejected',
      code: `${lane}_queue_failed`,
      message: String(error?.message || error || `${lane}_queue_failed`),
    };
  }
}

// This composes one user-visible collection intent. Delivery still uses the established
// detail/media/comment lanes, but all three are produced only after the single package has an
// explicit comment-coverage receipt.
export async function collectXhsNoteDetailPackage(wd = window, options = {}) {
  const commentLimit = normalizeXhsDetailCommentLimit(options.commentLimit);
  const scheduledCapability = options.taskSpec?.source === 'scheduled'
    ? options.taskSpec?.capabilitiesRequested?.[0]
    : '';
  // A normal scheduled lane remains narrow. The server-approved detail-page session is the
  // one exception: it explicitly asks the mature detail collector to prefetch comments while
  // still deferring every Package until that lane receives its own TaskSpec.
  const includeComments = options.includeComments === true
    || (options.includeComments !== false && !scheduledCapability);
  const note = await collectNote(wd, {
    ...options,
    deferLingganDelivery: true,
  });
  // A page session may spend much longer on comments than on the note itself.
  // Let the owner durably hand off the already-read detail before that slower
  // lane starts; comment failure must not hold its body hostage.
  if (typeof options.onDetailReady === 'function') {
    await options.onDetailReady(note);
  }

  let commentResult = {
    total: 0,
    comments: [],
    stopReason: includeComments ? 'unknown' : 'comments_not_requested',
  };
  if (includeComments) {
    try {
      commentResult = await collectComments({
        noteId: note.noteId,
        noteUrl: note.url,
        maxTotal: commentLimit,
        publicCommentCount: note.publicCommentCount ?? note.commentCount ?? note.comments,
        observedNoteId: note.noteId,
        maxSubComments: options.maxSubComments,
        expandSampledReplies: options.expandSampledReplies,
        taskSpec: options.taskSpec,
        observationSource: note.triggerSource,
        commentSessionKey:options.commentSessionKey,
        resumeCommentSessionKey:options.resumeCommentSessionKey,
        commentDepthMode: options.commentDepthMode,
        collectionRunId: options.collectionRunId,
        shouldStop: options.shouldStop,
        waitIfPaused: options.waitIfPaused,
        onProgress: options.onCommentProgress,
        onSnapshot: options.onCommentSnapshot,
        persist: options.persistComments !== false,
        emitReceipt: false,
      });
    } catch (error) {
      commentResult = {
        total: 0,
        comments: [],
        stopReason: 'comment_collection_failed',
        error: String(error?.message || error || 'comment_collection_failed'),
      };
    }
  }

  const receipt = buildXhsDetailCaptureReceipt({
    note,
    commentResult,
    requestedCommentLimit: commentLimit,
  });
  note.detailCapture = receipt;
  Object.assign(note, detailRecordFields(note));
  Object.defineProperty(note, '__xhsDetailPackage', {
    value: { comments: commentResult.comments, commentResult, receipt },
    enumerable: false,
    configurable: true,
  });
  await noteStore.upsert(note);

  if (options.deferLingganDelivery !== true) {
    if (!scheduledCapability || scheduledCapability === 'content_detail') {
      note.lingganDelivery = await attemptDetailLaneDelivery('content_detail', () => (
        emitCollectorReceipt('contentDetail', note, { platform: 'xhs', options })
      ));
    }
    if (!scheduledCapability || scheduledCapability === 'media_slots') {
      note.lingganMediaDelivery = await attemptDetailLaneDelivery('media_slots', () => (
        emitCollectorReceipt('mediaSlots', note, {
          platform: 'xhs',
          options: { ...options, commentRecords: commentResult.comments },
        })
      ));
    }
    if (!scheduledCapability && includeComments) {
      commentResult.lingganDelivery = await attemptDetailLaneDelivery('comments', () => emitCollectorReceipt('comments', commentResult, {
        platform: 'xhs',
        noteId: note.noteId,
        options: { maxTotal: commentLimit, maxSubComments: options.maxSubComments, commentDepthMode: options.commentDepthMode },
      }));
    }
    const discussionDelivery = includeComments ? commentLanes(commentResult.lingganDelivery, commentResult.comments)
      : { comments: 'not_applicable', replies: 'not_applicable' };
    const lanes = {
      content: note.lingganDelivery?.delivery || 'unknown',
      mediaSlots: note.lingganMediaDelivery?.delivery || 'unknown',
      comments: discussionDelivery.comments,
      replies: discussionDelivery.replies,
    };
    note.lingganDetailPackageDelivery = detailDelivery(lanes);
    Object.assign(note, detailRecordFields(note));
    await noteStore.upsert(note);
  }

  return { note, comments: commentResult.comments, commentResult, receipt };
}
