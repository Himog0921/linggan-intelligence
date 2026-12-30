import { emptyDocument, type Plan } from '../api';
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
  return <WritingLibrary standalone="collection" library={library} onClose={() => {}} onInsert={() => {}} onAttach={() => {}} />;
}

export function HistoryPicker({ domain, memberRef, role, workId, title, context, onInsert }: Props & {
  workId: string; title: string; context: string; onInsert: (text: string) => void;
}) {
  const library = useLibrary(scope(domain, title), true, memberRef, role, { workId });
  return <WritingLibrary standalone="picker" contextText={context} library={library}
    onClose={() => {}} onInsert={item => onInsert(item.text)} onAttach={() => {}} />;
}
