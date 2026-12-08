import { createContext, useContext } from 'react';
import type { CommandDialog } from './OpportunityCommandDialog';
import type { CommandReceipt, OpportunityCommand } from './types';

export type Replacement = NonNullable<CommandReceipt['backfill']>;
type CommandControls = {
  blocked: boolean;
  replacement: Replacement | null;
  run: (command: OpportunityCommand) => void;
  open: (dialog: CommandDialog) => void;
};

export const Commands = createContext<CommandControls | null>(null);
export const useOpportunityCommands = () => useContext(Commands);
