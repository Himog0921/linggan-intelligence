import { get, publications, url, type Publication } from '../../ops/api';

export { creationPublicationHref, type Publication } from '../../ops/api';

// The ledger can filter by business and publication, but has no title / body
// search parameter. Pagination and totals always refer to the authorized scope.
export async function readPublications(domain: string, page: number, query: string, signal?: AbortSignal) {
  const result = await get(url('publications', { domain, page: String(page) }), publications, signal);
  const terms = query.trim().toLowerCase().split(/\s+/u);
  const items = result.items.filter(item => {
    if (item.deleted) return false;
    const haystack = [item.title, item.body, item.account?.name, item.publisher].join(' ').toLowerCase();
    return terms.every(term => haystack.includes(term));
  });
  return { ...result, items };
}

export async function readPublication(domain: string, reference: string, signal: AbortSignal): Promise<Publication | null> {
  const result = await get(url('publications', { domain, publication_ref: reference }), publications, signal);
  return result.items.find(item => item.ref === reference && !item.deleted) ?? null;
}
