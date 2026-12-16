// Only the exact work frozen by the Operations command can open a page.
export function douyinExecutionUrl(id, source) {
  if (!/^[0-9]{15,22}$/.test(id)) return '';
  return ['video', 'note'].some(kind => source === `https://www.douyin.com/${kind}/${id}`) ? source : '';
}

export function douyinDetailForDelivery(note, plan) {
  if (!note || note.platform !== 'douyin' || note.platformContentId !== plan.contentExternalId
      || plan.lanes.some(lane => !['content_detail', 'media_slots'].includes(lane))
      || plan.commentLimit || plan.replyExpandLimit || !note.authorId
      || !note.title || note.title === '抖音视频_' + plan.contentExternalId) {
    throw new Error('detail_page_session_content_not_collected');
  }
  // The cache uses dy_ keys. Operations and its immutable source objects use the raw platform ID.
  return { ...note, noteId: note.platformContentId };
}
