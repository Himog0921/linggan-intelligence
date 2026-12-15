export type OpportunityKind =
  | "unanswered"
  | "weakly_answered"
  | "external_hit_adaptable"
  | "own_hit_reusable";

export type TopicSourceKind =
  | "own_hit"
  | "external_hit"
  | "comment_problem"
  | "manual_seed";

export type FallbackSourceKind = "own_hit" | "external_hit" | "comment_problem";

export interface TopicPoolPolicy {
  version: number;
  weeklyQuota: number;
  ownHitPct: number;
  externalHitPct: number;
  commentProblemPct: number;
  ownHitMinViews: number;
  externalHitMinLikes: number;
  cooldownWeeks: number;
  fallbackOrder: [FallbackSourceKind, FallbackSourceKind, FallbackSourceKind];
}

export interface BucketCounts {
  ownHit: number;
  externalHit: number;
  commentProblem: number;
}

export interface BucketSummary {
  policyVersionNo: number;
  targets: BucketCounts;
  directPicked: BucketCounts;
  fallbackPicked: BucketCounts;
  manualPicked: number;
  shortfalls: BucketCounts;
  available: BucketCounts;
}

export interface ManualSeedRecord {
  seedRef: string;
  domainRef: string;
  title: string;
  angle: string | null;
  referenceUrl: string | null;
  note: string | null;
  priorityWeek: string | null;
  createdByMemberRef: string;
  createdByName: string;
  createdAt: string;
  withdrawn: boolean;
}

export interface ManualSeedInput {
  title: string;
  angle?: string | null;
  referenceUrl?: string | null;
  note?: string | null;
  priorityWeek?: string | null;
}

export interface SourceCounts {
  ownHit: number;
  externalHit: number;
  commentProblem: number;
  manualSeed: number;
}

export type PickStatus =
  | "awaiting_claim"
  | "writing"
  | "published"
  | "hit"
  | "miss"
  | "withdrawn";

export type IneligibleReason =
  | "cooling_down"
  | "guardrail_blocked"
  | "no_valid_angle"
  | "no_live_voice"
  | "handed_to_reuse"
  | "below_threshold"
  | "no_readable_material";

export type AnswerStatus = "direct" | "partial" | "not_applicable" | "unmatched" | "unknown";
export type JudgementSource = "ai" | "human";

export type CorrectionReason =
  | "wrong_merge"
  | "not_target_audience"
  | "angle_unfit"
  | "recently_done"
  | "other";

export type DisputeKind =
  | "not_answering_this_problem"
  | "wrong_answer_status";

export type Actor = { type: "system" } | { type: "human"; memberRef: string; displayName: string };

export interface CommentRef { contentRef: string; commentExternalId: string }

export interface Voice {
  commentRef: CommentRef;
  text: string | null;
  likes: number | null;
  commentedOn: string | null;
  timeBasis: "platform" | "first_observed" | null;
  work: { workRef: string; title: string | null };
  tombstone: boolean;
}

export interface WhyFacts {
  demand: { recentNew: number | null; total: number | null };
  gap: {
    kind: OpportunityKind | null;
    externalCount: number | null;
    externalTopLikes: number | null;
    ownCount: number | null;
    ownTopReads: number | null;
  };
  feasible: {
    validAngles: number | null;
    anglesPending: boolean;
    draft: "passed" | "blocked" | "not_generated";
  };
  rank: { position: number | null; quota: number; inQueue: boolean };
  backfill: null | {
    replacedPickRef: string;
    replacedProblem: string;
    replacedRank: number;
    cause: "marked_wrong" | "guardrail_blocked";
    reason: CorrectionReason | null;
    note: string | null;
  };
}

export interface Rules {
  policyVersion: string;
  recentWindowDays: number;
  sampleSmallThreshold: number;
  voicesPerCard: number;
  externalHitLikes: number | null;
  ownHitReads: number | null;
  quota: number;
  minExploration: number;
  cooldownWeeks: number | null;
  maturityDays: number;
  rankRule: "recent_new_desc_then_total_desc";
}

export interface WeekPage {
  domain: { domainRef: string; name: string };
  week: {
    week: string;
    weekLabel: string;
    range: { start: string; end: string };
    isCurrent: boolean;
    pickedAt: string | null;
    nextPickAt: string;
  };
  availableWeeks: Array<{ week: string; weekLabel: string }>;
  rules: Rules;
  policy?: TopicPoolPolicy;
  bucketSummary?: BucketSummary | null;
  data: {
    snapshotRef: string | null;
    asOf: string | null;
    state: "ready" | "refreshing" | "unavailable";
    reason?: string;
  };
  weekStats: {
    validPicks: number;
    quota: number;
    claimed: number;
    published: number | null;
    backfills: number;
    shortfall: number;
    bySource?: SourceCounts;
  };
  performance: {
    window: { start: string; end: string };
    opportunity: { hits: number | null; published: number | null; hitRate: number | null; pendingMaturity: number | null };
    otherSources: { hits: number | null; published: number | null; hitRate: number | null; label: string };
    bySource?: {
      ownHit: { hits: number | null; published: number | null; hitRate: number | null; pendingMaturity: number | null };
      externalHit: { hits: number | null; published: number | null; hitRate: number | null; pendingMaturity: number | null };
      commentProblem: { hits: number | null; published: number | null; hitRate: number | null; pendingMaturity: number | null };
      manualSeed: { hits: number | null; published: number | null; hitRate: number | null; pendingMaturity: number | null };
    };
    weeks: Array<{
      week: string; weekLabel: string;
      picked: number | null; hit: number | null; publishedMiss: number | null; withdrawnUnpublished: number | null;
    }>;
  };
  autoProtection:
    | { state: "not_triggered" }
    | { state: "not_evaluable"; reason: "no_published_data" | "below_min_published" | "waiting_for_second_week" }
    | { state: "triggered"; triggeredAt: string; rule: "gap_10pp_two_weeks" | "zero_hits_15"; detail: string };
  handled: Array<{
    decisionRef: string;
    at: string;
    kind: "guardrail_blocked" | "marked_wrong" | "recorded_wrong" | "backfilled" | "undone";
    problem: string;
    rank: number | null;
    actor: Actor;
    backfillProblem: string | null;
    backfillDecisionRef?: string | null;
    reason: CorrectionReason | null;
    undoable: boolean;
  }>;
  picks: PickCard[];
  queue: Array<{
    sourceKind?: TopicSourceKind;
    sourceRef?: string;
    sourceMeta?: Record<string, unknown> | null;
    problemRef: string;
    problem: string;
    rank: number;
    recentNew: number | null;
    total: number | null;
    nextBackfill: boolean;
  }>;
  ineligible: Array<{
    sourceKind?: TopicSourceKind;
    sourceRef?: string;
    problemRef: string;
    problem: string;
    reason: IneligibleReason;
    until: string | null;
  }>;
  ineligibleTotal: number;
}

export interface PickCard {
  pickRef: string;
  sourceKind?: TopicSourceKind;
  sourceRef?: string;
  sourceMeta?: Record<string, unknown> | null;
  fallbackFrom?: FallbackSourceKind | null;
  problemRef: string;
  problem: string;
  rank: number | null;
  kind: OpportunityKind | null;
  status: PickStatus;
  total: number | null;
  recentNew: number | null;
  works: number | null;
  sampleSmall: boolean | null;
  why: WhyFacts;
  owner: { memberRef: string; displayName: string } | null;
  owners?: Array<{ memberRef: string; displayName: string }>;
  claimedByMe?: boolean;
  reads: number | null;
  backfill: boolean;
  lastPickedWeek: string | null;
  correction: null | { decisionRef: string; kind: "recorded_wrong"; reason: CorrectionReason; undoable: true };
  draft: null | { creationIdeaRef: string; creationWorkRef: string | null };
  actions: Array<"claim" | "open_draft" | "mark_wrong" | "record_wrong" | "undo">;
}

export interface OpportunityDetail {
  week: string;
  problemRef: string;
  redirectedFrom: string | null;
  problem: string;
  rules: Rules;
  data: { snapshotRef: string; asOf: string };
  readouts: { total: number | null; recentNew: number | null; works: number | null; externalAnswers: number | null };
  kind: OpportunityKind | null;
  sampleSmall: boolean | null;
  pick: PickCard | null;
  why: WhyFacts;
  voices: Voice[];
  angles: Array<{
    angleRef: string;
    title: string;
    rationale: string;
    citation: { commentRef: CommentRef; quote: string | null; tombstone: boolean };
    adoptedByDraft: boolean;
  }>;
  existing: {
    external: Array<{
      workRef: string;
      title: string | null;
      author: { creatorId: string; name: string | null };
      likes: number | null;
      status: AnswerStatus;
      source: JudgementSource;
      excerpt: string | null;
      disputable: boolean;
    }> | null;
    own: Array<{
      publicationRef: string;
      title: string | null;
      week: string | null;
      reads: number | null;
    }> | null;
  };
  history: Array<{
    week: string; weekLabel: string;
    pickRef: string;
    status: PickStatus;
    reads: number | null;
    corrections: Array<{ decisionRef: string; kind: "marked_wrong" | "recorded_wrong"; reason: CorrectionReason; at: string; undone: boolean }>;
  }>;
}

export interface TopicItemDetail {
  domain: { domainRef: string; name: string };
  week: string;
  sourceKind: Exclude<TopicSourceKind, "comment_problem">;
  sourceRef: string;
  title: string;
  rules: Rules;
  data: { asOf: string | null };
  pick: PickCard | null;
  detail: Record<string, unknown>;
  history: OpportunityDetail["history"];
}

export interface OpportunityPageInfo {
  limit: number;
  hasMore: boolean;
  nextCursor: string | null;
  asOf: string;
  restarted: boolean;
}

export interface SourcePage<T> {
  items: T[];
  total: number;
  page: OpportunityPageInfo;
  redirectedFrom?: string;
}

export interface MentionedWork {
  workRef: string;
  title: string | null;
  author: { creatorId: string; name: string | null };
  likes: number | null;
  mentioners: number | null;
  answer: { status: AnswerStatus; source: JudgementSource } | null;
}

export type CommentScope = 'all' | 'recent';
export type CommentSort = 'likes' | 'newest';
export type PickAction = PickCard['actions'][number];

export type OpportunityCommand =
  | { type: 'claim'; pickRef: string }
  | { type: 'correct'; pickRef: string; reason: CorrectionReason; note: string | null }
  | { type: 'undo'; decisionRef: string }
  | { type: 'dispute'; problemRef: string; workRef: string; kind: DisputeKind; note: string | null };

export interface CommandReceipt {
  requestRef: string;
  outcome: 'applied' | 'rejected';
  code: string | null;
  decisionRef: string | null;
  actor: Actor;
  pick: PickCard | null;
  backfill: null | {
    pickRef: string;
    problemRef: string;
    sourceKind?: TopicSourceKind;
    sourceRef?: string;
    problem: string;
    rank: number;
  };
  shortfall: boolean;
  effectiveWeek: string | null;
}
