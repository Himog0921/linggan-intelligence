/** The only research reading contract. Raw is held in memory for explicit JSON export. */
export type MaterialKind = 'body' | 'tags' | 'image' | 'audio';
export type SourceState = 'present' | 'known_empty' | 'not_acquired' | 'not_applicable' | 'restricted';
export type Speaker = 'author' | 'other' | 'unconfirmed';
export type ReadingProducer = 'platform' | 'ordinary_ocr' | 'local_vision' | 'cloud_vision' | 'asr' | 'human_edit';
export type Adoption = 'automatic' | 'human_adopted' | 'human_edited';
export type Verification = 'unchecked' | 'verified';
export type ReadingReviewAction = 'edit';
export interface ReadingReviewSummary {
  commandRef: string; actor: string; reason: string; action: 'adopt' | 'edit' | 'keep' | 'pending' | 'reject'; reviewedAt: string;
}
export interface DossierIssue {
  key: string; code: string; message: string; resolution: 'reading_edit' | 'source_refresh'; blockRef?: string | null;
}
export interface BlockLocation {
  /** Normalized x, y, width, height. Never synthesized from reading order. */
  bbox?: readonly [number, number, number, number] | null;
  time?: { startMs: number; endMs: number } | null;
}
interface BlockBase extends BlockLocation {
  ref: string; speaker?: Speaker; issues?: DossierIssue[];
  contentType?: 'extracted_text' | 'visual_description';
  regionRef?: string; regionLabel?: string;
  sourceRole?: 'main_title' | 'body' | 'chapter_heading' | 'subtitle' | 'background' | 'ui' | 'brand' | 'call_to_action' | 'other' | 'uncertain';
  parameters?: { subject: string; attribute: 'rating' | 'age' | 'players' | 'duration'; value: string; basis: 'package' | 'author_experience' | 'rule'; sourceRegionRef?: string; bindingStatus?: 'unconfirmed'; basisStatus?: 'unconfirmed' }[];
}
export type DossierBlock = BlockBase & (
  | { kind: 'heading'; text: string; level?: number }
  | { kind: 'paragraph' | 'quote' | 'gap'; text: string }
  | { kind: 'list'; items: string[]; ordered: boolean; start?: number }
  | { kind: 'table'; columns: string[]; rows: string[][] }
  | { kind: 'dialogue'; turns: { speaker: Speaker; text: string }[] }
);
export interface DossierMaterial {
  ref: string; kind: MaterialKind; slotKey: string | null; page: number | null;
  pageSource?: { basis: 'same_verified_bytes'; sourceRef: string; sourceVersion: string; slotKey: string };
  sourceState: SourceState; sourceRef: string | null; sourceVersion: string | null;
  currentRevisionRef: string | null; originalUrl: string | null;
  reading: { generatedBy: ReadingProducer; adoption: Adoption; verification: Verification; ruleVersion: string; formattedOrigin?: boolean; review: ReadingReviewSummary | null } | null;
  processing?: { state: 'pending' | 'running' | 'completed' | 'failed' | 'cancelled' | 'invalidated'; reason: string | null } | null;
  blocks: DossierBlock[]; issues: DossierIssue[];
}
export interface DossierNote {
  platform: string; sourceUrl: string | null; platformTitle: string | null;
  titleSource: { sourceRef: string | null; sourceVersion: string | null } | null;
  displayTitle: string | null; displayTitleBasis: 'platform' | 'cover' | 'missing'; titleBlockRefs: string[];
}
export interface DossierCoverage {
  imageInventory: { basis: 'platform_image_list' | 'observed_set'; expectedPages: number | null; acquiredPages: number; processedPages: number; missingPages: number[]; unknownOrder: boolean };
  sources: Record<'body' | 'images' | 'audio', { state: 'available' | 'known_empty' | 'not_acquired' | 'not_applicable' | 'restricted' | 'partial' | 'not_processed'; units: number; readings: number }>;
  issues: DossierIssue[];
}
export interface DossierSelection {
  mode: 'full' | 'explicit'; kinds: MaterialKind[]; unitRefs: string[]; blockRefs: string[]; imagePages: number[];
  omittedUnits: number; completeRevision: string;
}
export type ReadingSectionKind = 'publication' | 'images' | 'audio';
interface ReadingGroupBase {
  ref: string;
  blockRefs: string[];
  continuation: { fromPrevious: boolean; toNext: boolean };
}
/** A reference-only arrangement produced by the canonical backend owner. */
export type ReadingGroup = ReadingGroupBase & (
  | { mode: 'blocks' | 'list' | 'table' | 'tags' }
  | { mode: 'heading' | 'paragraph' | 'transcript_paragraph'; joiners: ('' | ' ' | '\n' | '，')[] }
);
export interface ReadingSection { ref: string; kind: ReadingSectionKind; groups: ReadingGroup[]; gaps: { beforeGroupRef: string | null; missingPages: number[] }[] }
export interface DossierReadingView { mainBlockRefs: string[]; supplementBlockRefs: string[]; sections: ReadingSection[] }
export interface Dossier {
  contract: 'research-dossier.v2'; workRef: string; revision: string; materialRevision: string; asOf: string;
  note: DossierNote; materials: DossierMaterial[]; readingView: DossierReadingView; coverage: DossierCoverage;
  attachments: Record<'comments' | 'author' | 'interaction', { href: string }>;
  selection: DossierSelection; raw: unknown;
}
export interface DossierPayload { dossier: Dossier }
export interface ReadingReviewRequest {
  commandRef: string; unitRef: string; sourceVersion: string | null; expectedCurrentRevisionRef: string | null;
  action: ReadingReviewAction; editedBlocks: DossierBlock[]; verified: boolean; resolvedIssueKeys: string[];
  actor: string; reason: string;
}
export interface ReadingReviewReceipt {
  commandRef: string; unitRef: string; action: ReadingReviewAction;
  currentRevisionRef: string | null; adoption: Adoption | null; verification: Verification | null; reviewRef: string | null;
}
export interface DossierComment {
  sourceRef: string;
  parentSourceRef: string | null;
  rootSourceRef?: string | null;
  replyTargetConfirmed?: boolean | null;
  publishedAtText?: string | null;
  publishedAtEpochMs?: number | null;
  relation: 'ROOT' | 'REPLY';
  body: string | null;
  readingBody: string | null;
  isNoteAuthor: boolean | null;
  likeCount: number | null;
}
export interface DossierCommentPage { items: DossierComment[]; total: number | null; nextCursor: string | null }
