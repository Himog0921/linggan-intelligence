import { createContext } from 'react';
import type { Picked, Plan } from '../writing/api';
import type { DiscoveryOrigin } from './discoveryReturn';
import type { TakeReceipt, useWritingSelection } from '../writing/selection';

export const WritingEntryContext = createContext<{
  selection: ReturnType<typeof useWritingSelection>;
  member: string;
  targetDomain: string;
  current: Plan | null;
  unavailable: boolean;
  origin: () => DiscoveryOrigin;
  busy: boolean;
  error: unknown;
  take: (title: string, plan?: string, group?: Picked[]) => Promise<TakeReceipt | null>;
  undo: (receipt: TakeReceipt) => Promise<boolean>;
  enter: (title: string, plan?: string, group?: Picked[]) => Promise<void>;
} | null>(null);
