import { useQuery } from '@tanstack/react-query';
import { ActionButton } from '../../shared/ActionButton';
import shared from './Opportunity.module.css';
import { readV2Status } from './v2/api';
import { OpportunityV2Workspace } from './v2/OpportunityV2Workspace';

export function OpportunityEntry() {
  const status = useQuery({
    queryKey: ['opportunity', 'v2', 'status'],
    queryFn: ({ signal }) => readV2Status(signal),
    retry: false,
  });
  if (status.isPending) return <p role="status">正在确认机会卡状态…</p>;
  if (status.isError) {
    return (
      <div className={shared.standalone} role="alert">
        <p>暂时无法确认机会卡状态，请重试。</p>
        <ActionButton onClick={() => void status.refetch()}>重试</ActionButton>
      </div>
    );
  }
  if (status.data !== true) {
    return <p className={shared.standalone} role="status">机会卡当前未启用。</p>;
  }
  return <OpportunityV2Workspace />;
}
