// Match the evidence library's work forms at the display boundary.
export function workKind(type) {
  if (type === 'video') return 'video';
  if (type === 'normal' || type === 'image_text') return 'image_text';
  return 'unknown';
}

export function workKindLabel(type) {
  return { video: '视频', image_text: '图文', unknown: '未知' }[workKind(type)];
}

export function observedWorkBody(work = {}) {
  const title = typeof work.title === 'string' ? work.title.trim() : '';
  const body = typeof work.bodyText === 'string' ? work.bodyText : null;
  const sourceFields = [work.content, work.desc, work.description];
  // Older local rows could fill bodyText from title alone. Require a native
  // text field to corroborate equal text or an explicitly empty body.
  if (body?.trim() && body.trim() !== title) return body;
  return sourceFields.find(value => typeof value === 'string' && value.trim())
    ?? sourceFields.find(value => typeof value === 'string') ?? null;
}
