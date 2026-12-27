export const publicationSummariesPath = "/api/insights/work-summaries";

const uuid = /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/;

export function publicationSummaryRead(request, { origin, domains }) {
  const url = new URL(request.url());
  if (url.origin !== origin || url.pathname !== publicationSummariesPath || url.search ||
      request.method() !== "POST") return null;

  const { referer, "content-type": contentType } = request.headers();
  if (!referer || !/^application\/json(?:\s*;|$)/i.test(contentType ?? "")) return null;
  let body;
  try {
    // The referrer is captured when the request is sent and survives a page change.
    const source = new URL(referer);
    if (source.origin !== origin || source.pathname !== "/ops/publications") return null;
    body = request.postDataJSON();
  } catch {
    return null;
  }
  if (!body || Object.keys(body).length !== 2 || !domains.has(body.domain_ref) ||
      !Array.isArray(body.subjects) || body.subjects.length < 1 || body.subjects.length > 100) return null;

  const refs = new Set();
  for (const subject of body.subjects) {
    if (!subject || Object.keys(subject).length !== 3 || subject.source_kind !== "publication" ||
        typeof subject.subject_ref !== "string" || !uuid.test(subject.subject_ref) ||
        subject.key !== subject.subject_ref || refs.has(subject.subject_ref)) return null;
    refs.add(subject.subject_ref);
  }
  return body;
}
