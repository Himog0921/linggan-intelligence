import { repairFields } from '../../shared/replyCoverage.js';
import { commentStore } from '../../db/commentStore.js';
import { COMMENT_DEPTH_MODE } from '../../shared/constants.js';
import { showActionDialog } from './ActionDialog.jsx';
import { commentFields, readRememberedAllReplies, writeRememberedAllReplies } from './collectionFields.js';

export async function showCommentLimitDialog({ noteId, defaultDepthMode, confirmText = '开始采集' } = {}) {
  const initialAllReplies = defaultDepthMode != null
    ? defaultDepthMode === COMMENT_DEPTH_MODE.ALL_REPLIES
    : readRememberedAllReplies(false);
  const values = await showActionDialog({
    title: '采集评论', confirmText,
    fields: [...commentFields({ allReplies: initialAllReplies }),
      ...repairFields(noteId ? await commentStore.coverage(noteId) : [])],
  });
  if (!values) throw new Error('用户已取消');
  if (!values.repairRoot) writeRememberedAllReplies(Boolean(values.allReplies));
  return {
    noteId, repairRoot: values.repairRoot,
    maxComments: Number(values.maxTotal),
    commentDepthMode: values.allReplies ? COMMENT_DEPTH_MODE.ALL_REPLIES : COMMENT_DEPTH_MODE.TWO_LEVEL,
  };
}
