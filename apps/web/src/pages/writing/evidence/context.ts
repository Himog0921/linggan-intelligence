import type { PaperFields } from '../paperRanges';
import type { LibraryItem } from '../library/model';
import { createContext, useContext } from 'react';
import type { Paragraph, Plan } from '../api';
import type { EvidenceItem, EvidenceLibrary, Note } from './model';

export interface EvidenceState {
  docked?: boolean;
  insertRef: React.RefObject<((item:LibraryItem)=>void) | null>;
  dock?: React.ReactNode;
  closeDock?: () => void;
  draft: Plan;
  paragraphs: Paragraph[];
  library: EvidenceLibrary;
  onRequestLibrary?: () => void;
  notes: Note[];
  attach: (paragraphId: string, item: EvidenceItem) => void;
  unlink: (paragraphId: string) => void;
  inspect: (paragraphId: string, sourceId: string) => void;
  openNotes: (paragraphId?: string) => void;
  outline: () => void;
  focus: (paragraphId: string) => void;
  fields: React.RefObject<PaperFields>;
}

export const EvidenceContext = createContext<EvidenceState | null>(null);

export function useEvidence() {
  const state = useContext(EvidenceContext);
  if (!state) throw new Error('段旁证据需要放在写案编辑区内。');
  return state;
}
