import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { lastEditor } from '../creationRows';
import { emptyDocument, listPlans, writingUrl, type Plan } from '../api';
import { ImmersiveFeed } from './Feed';
import { useLibrary } from './useLibrary';
import { WritingLibrary } from './WritingLibrary';

type Props = { domain: string; memberRef: string; role?: string };

function scope(domain: string, title = ''): Plan {
  return { domain_ref: domain, title, plan_ref: '', revision: 0, updated_at: '', document: emptyDocument(), sources: [] };
}

export function PersonalCollection({ domain, memberRef, role, hideExperiences = role === 'admin' }: Props & {
  hideExperiences?: boolean;
}) {
  const library = useLibrary(scope(domain), true, memberRef, role, { collection: true, hideExperiences });
  const latest = useQuery({
    queryKey: ['writing-library', memberRef, domain, role, 'latest'], gcTime: 0, retry: false,
    queryFn: ({ signal }) => listPlans(domain, null, signal),
  });
  const recent = lastEditor(memberRef, domain);
  const plans = latest.data?.items;
  const plan = plans?.find(item => 'plan:' + item.plan_ref === recent) ?? plans?.[0];
  return <>
    {latest.isError && <button type="button" onClick={() => void latest.refetch()}>重新读取最近写案</button>}
    {latest.isSuccess && !plan && <a href={writingUrl(domain)}>去我的创作开写案</a>}
    <WritingLibrary standalone="collection" library={library}
      destination={plan ? writingUrl(domain, plan.plan_ref) : undefined} onClose={() => {}} onInsert={() => {}} onAttach={() => {}} />
  </>;
}

export function HistoryPicker({ domain, memberRef, role, workId, title, context, onInsert }: Props & {
  workId: string; title: string; context: string; onInsert: (text: string) => void;
}) {
  const library = useLibrary(scope(domain, title), true, memberRef, role, { workId });
  const [immersive, setImmersive] = useState(false);
  return <>
    <WritingLibrary standalone="picker" contextText={context} library={library} onImmerse={() => setImmersive(true)}
      onClose={() => {}} onInsert={item => onInsert(item.text)} onAttach={() => {}} />
    {immersive && <ImmersiveFeed library={library} onClose={() => setImmersive(false)} />}
  </>;
}
