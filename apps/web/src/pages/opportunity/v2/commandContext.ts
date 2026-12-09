import { createContext, useContext, type ReactNode } from 'react';
import type { CommandDialog } from './OpportunityCommandDialog';
import type { CommandReceipt, OpportunityCommand } from './types';

export type Replacement = NonNullable<CommandReceipt['backfill']>;
type CommandControls = {
  blocked: boolean;
  replacement: Replacement | null;
  run: (command: OpportunityCommand) => void;
  open: (dialog: CommandDialog) => void;
  /** 操作回执与重试入口。由页面放在工具栏下方或决策栏里，靠近触发位置；为 null 时由对话框或读取失败区承载。 */
  notice: ReactNode;
};

export const Commands = createContext<CommandControls | null>(null);
export const useOpportunityCommands = () => useContext(Commands);
