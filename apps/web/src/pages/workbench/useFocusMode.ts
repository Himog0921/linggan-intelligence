import { useEffect } from 'react';
import { useLocation, useSearchParams } from 'react-router';
import { rememberEditor } from '../writing/creationRows';

export function useFocusMode(memberRef: string | undefined, domain: string, work: string | null) {
  useEffect(() => {
    if (memberRef && domain && work) rememberEditor(memberRef, domain, 'work:' + work);
  }, [memberRef, domain, work]);
  const [params, setParams] = useSearchParams();
  const { state } = useLocation();
  function setFocus(next: boolean) {
    const query = new URLSearchParams(params);
    if (next) query.set('focus', '1');
    else query.delete('focus');
    setParams(query, { replace: true, state });
  }
  return { focusRequested: params.get('focus') === '1', setFocus };
}
