import { createContext } from 'react';
import type { Picked, Plan } from '../writing/api';
import type { useWritingSelection } from '../writing/selection';

export const WritingEntryContext = createContext<{
  selection: ReturnType<typeof useWritingSelection>;
  member: string;
  targetDomain: string;
  current: Plan | null;
  unavailable: boolean;
  busy: boolean;
  error: unknown;
  enter: (title: string, plan?: string, group?: Picked[]) => Promise<void>;
} | null>(null);
