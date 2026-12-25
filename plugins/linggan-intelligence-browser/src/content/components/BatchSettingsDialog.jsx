import { BATCH_CONFIG, COMMENT_DEPTH_MODE } from '../../shared/constants.js';
import { XHS_SEARCH_FILTERS, normalizeXhsSearchFilters } from '../../platforms/xhs/searchFilters.js';
import { showActionDialog } from './ActionDialog.jsx';
import { batchFields, readRememberedAllReplies, writeRememberedAllReplies } from './collectionFields.js';

export async function showBatchSettingsDialog({
  title = '批量作品', enableTopLikes = true, enableSearchFilters = false,
  defaultSearchFilters = XHS_SEARCH_FILTERS.defaults, enableCommentDepth = false,
  enableCommentLimit = false, defaultDepthMode,
} = {}) {
  const initialAllReplies = defaultDepthMode != null
    ? defaultDepthMode === COMMENT_DEPTH_MODE.ALL_REPLIES
    : readRememberedAllReplies(false);
  const fields = batchFields({
    max: BATCH_CONFIG.maxPerSession, count: 10, topLikes: enableTopLikes && !enableSearchFilters,
    withComments: enableCommentLimit, withDepth: enableCommentDepth,
    allReplies: initialAllReplies,
  });
  if (enableSearchFilters) {
    const current = normalizeXhsSearchFilters(defaultSearchFilters);
    for (const [name, group] of Object.entries(XHS_SEARCH_FILTERS.groups)) {
      fields.push({ name, type: 'select', label: group.title, options: group.options, defaultValue: current[name] });
    }
  }
  const values = await showActionDialog({ title, confirmText: '开始采集', fields });
  if (!values) throw new Error('用户已取消');
  if (enableCommentDepth) writeRememberedAllReplies(Boolean(values.allReplies));
  return {
    reviewTargets: values.reviewTargets, count: Number(values.maxCount), topByLikes: Boolean(values.topByLikes),
    searchFilters: normalizeXhsSearchFilters(values), commentLimit: Number(values.maxCommentsPerVideo || 0),
    commentDepthMode: values.allReplies ? COMMENT_DEPTH_MODE.ALL_REPLIES : COMMENT_DEPTH_MODE.TWO_LEVEL,
  };
}
