import { useQuery } from '@tanstack/react-query';
import { OpportunityPage } from './OpportunityPage';
import { readV2Status } from './v2/api';
import { OpportunityV2Workspace } from './v2/OpportunityV2Workspace';

export function OpportunityEntry() {
  const status = useQuery({
    queryKey: ['opportunity', 'v2', 'status'],
    queryFn: ({ signal }) => readV2Status(signal),
    retry: false,
  });
  if (status.isPending) return <p role="status">正在确认机会卡状态…</p>;
  return status.data === true ? <OpportunityV2Workspace /> : <OpportunityPage />;
}
