import { COMMENTS_PATH, EVIDENCE_PATH, OPPORTUNITY_PATH, WORKBENCH_PATH } from '../../../app/pages';
import type { CommentRef, TopicSourceKind } from './types';

export function opportunityV2Link(
  domain: string,
  week?: string,
  problem?: string,
  sourceKind?: TopicSourceKind,
): string {
  const query = new URLSearchParams({ domain });
  if (week && week !== 'current') query.set('week', week);
  if (problem) {
    if (sourceKind && sourceKind !== 'comment_problem') {
      query.set('sourceKind', sourceKind);
      query.set('sourceRef', problem);
    } else {
      query.set('problem', problem);
    }
  }
  return `${OPPORTUNITY_PATH}?${query}`;
}

export function opportunityDraftLink(domain: string, work: string): string {
  return `${WORKBENCH_PATH}?${new URLSearchParams({ domain, work, view: 'body' })}`;
}

export function opportunityCommentLink(domain: string, comment: CommentRef): string {
  return `${COMMENTS_PATH}?${new URLSearchParams({
    domain, view: 'comments', detail: 'comment', commentWorkRef: comment.contentRef, commentExternalId: comment.commentExternalId,
  })}`;
}

export function opportunityWorkLink(domain: string, work: string): string {
  return `${EVIDENCE_PATH}?${new URLSearchParams({ domain, work })}`;
}
