import { useCallback, useContext, useEffect, useState } from 'react';
import { UNSAFE_DataRouterContext } from 'react-router';
import { ActionButton } from '../../shared/ActionButton';
import { Dialog } from './ui';
import { c } from './styles';
import { RouteLeaveBlocker, type RouteBlocker } from './RouteLeaveBlocker';

/** S1 Ops adapter. Dismissal never aborts or replaces the original target request. */
export function useOpsLeave({ dirty, pending = false, onClose }: { dirty: boolean; pending?: boolean; onClose: () => void }) {
  const hasDataRouter = useContext(UNSAFE_DataRouterContext) !== null;
  const [intent, setIntent] = useState<'close' | 'switch_period'>('close');
  const [action, setAction] = useState<(() => void) | null>(null);
  const [blockedRoute, setBlockedRoute] = useState<RouteBlocker | null>(null);
  const handleBlocked = useCallback((blocker: RouteBlocker | null) => {
    setBlockedRoute(blocker);
  }, []);
  useEffect(() => {
    if (!dirty && !pending) return;
    const protect = (event: BeforeUnloadEvent) => { event.preventDefault(); event.returnValue = ''; };
    window.addEventListener('beforeunload', protect);
    return () => window.removeEventListener('beforeunload', protect);
  }, [dirty, pending]);
  const activeRouteBlocker = blockedRoute?.state === 'blocked' ? blockedRoute : null;
  const keep = () => {
    setAction(null);
    if (activeRouteBlocker) {
      setBlockedRoute(null);
      activeRouteBlocker.reset();
    }
  };
  const confirm = () => {
    if (action) {
      const next = action;
      setAction(null);
      next();
      return;
    }
    if (activeRouteBlocker) {
      setBlockedRoute(null);
      activeRouteBlocker.proceed();
    }
  };
  const requestLeave = (next: () => void = onClose, purpose: 'close' | 'switch_period' = 'close') => { if (dirty || pending) { setIntent(purpose); setAction(() => next); } else next(); };
  const routePrompt = action === null && activeRouteBlocker !== null;
  const showDialog = action !== null || activeRouteBlocker !== null;
  const dialog = showDialog ? (
    <Dialog label={pending ? '原请求仍待核实' : '放弃未应用的修改？'} onClose={keep}>
      <div className={c('ops-dialog-body')}>
        <h2>{pending ? '原请求仍待核实' : '放弃未应用的修改？'}</h2>
        <p>
          {pending
            ? routePrompt
              ? '离开当前页面不会停止原请求；留在当前页可继续核实同一个请求，不重复建立提交。'
              : intent === 'switch_period'
                ? '切换周期不会停止原请求。返回原周期后继续核实同一个请求，不重复建立目标修改。'
                : '收起不会停止原请求。重新打开后继续核实同一个请求，不重复建立目标修改。'
            : '修改尚未应用；继续编辑会保留当前输入。'}
        </p>
      </div>
      <footer>
        <ActionButton autoFocus onClick={keep}>继续编辑</ActionButton>
        <ActionButton onClick={confirm}>
          {routePrompt
            ? pending
              ? '离开并继续跟踪'
              : '放弃修改并离开'
            : intent === 'switch_period'
              ? pending
                ? '切换并继续跟踪'
                : '放弃修改并切换'
              : pending
                ? '收起并继续跟踪'
                : '放弃修改'}
        </ActionButton>
      </footer>
    </Dialog>
  ) : null;
  return {
    requestClose: () => requestLeave(), requestLeave,
    confirmation: hasDataRouter ? (
      <>
        <RouteLeaveBlocker when={dirty || pending} onBlocked={handleBlocked} />
        {dialog}
      </>
    ) : dialog,
  };
}
