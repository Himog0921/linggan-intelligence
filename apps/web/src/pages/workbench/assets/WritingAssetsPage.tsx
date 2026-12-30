import '../studio/studio.css';
import '../studio/studio-app.css';
import { useEffect, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { Link, useBlocker, useNavigate, useSearchParams } from 'react-router';
import { ActionButton } from '../../../shared/ActionButton';
import { LoadingState } from '../../../shared/LoadingState';
import { InlineNotice } from '../../../shared/InlineNotice';
import { OpsFrame } from '../../ops/OpsFrame';
import { OpsScopePicker } from '../../ops/OpsScopePicker';
import { domains } from '../../insights/api';
import { writingUrl } from '../../writing/api';
import { WritingDialog } from '../../writing/WritingDialogs';
import { AssetsLibrary } from './AssetsLibrary';
import styles from './WritingAssets.module.css';

export function WritingAssetsPage({ memberRef, role }: { memberRef: string; role: string }) {
  const [params] = useSearchParams();
  const navigate = useNavigate();
  const [dirty, setDirty] = useState(false);
  const [pending, setPending] = useState(false);
  const blocker = useBlocker(dirty || pending);
  const scope = useQuery({ queryKey: ['writing', memberRef, 'domains'], queryFn: ({ signal }) => domains(signal), gcTime: 0 });
  const choices = scope.data?.domains ?? [];
  const domain = params.get('domain') || scope.data?.selected || choices[0]?.ref || '';
  const allowed = choices.some(item => item.ref === domain);
  const initialKind = params.get('tab') === 'identity' && role === 'admin' ? 'identity' :
    params.get('tab') === 'methods' ? 'methods' : 'collection';
  useEffect(() => { document.title = '写作资产 · 灵感'; }, []);
  return <OpsFrame section="creation" domain={domain} creationPageKey="assets" restricted={role !== 'admin'}
    scope={<OpsScopePicker creation options={choices.map(({ ref, name }) => ({ domainRef: ref, name }))} value={domain}
      loading={scope.isPending} failed={scope.isError} onChange={next => {
        if (next !== domain) void navigate('/ops/creation?' + new URLSearchParams({ domain: next, section: 'assets' }));
      }} />}>
    <main className={'gm-studio assets-page ' + styles.page} aria-label="写作资产">
      <header className={styles.header}>
        <h1>写作资产</h1>
        {allowed && <Link to={writingUrl(domain)}>我的创作 ↗</Link>}
      </header>
      {scope.isPending ? <LoadingState phase="initial" subject="可见领域" /> : scope.isError ?
        <InlineNotice tone="error" action={<ActionButton onClick={() => void scope.refetch()}>重试</ActionButton>}>领域读取失败。</InlineNotice> :
        !allowed ? <p role="status">当前领域不可用，请选择可见领域。</p> :
          <AssetsLibrary key={domain + initialKind} memberRef={memberRef} domainRef={domain} role={role} initialKind={initialKind}
            onPendingChange={setPending} onDirtyChange={setDirty} />}
      {blocker.state === 'blocked' && <WritingDialog title={pending ? '正在保存' : '有未保存的编辑'} onClose={blocker.reset}>
        <p>{pending ? '请等本次保存完成。' : '离开会丢弃当前未保存的内容。'}</p>
        <ActionButton onClick={blocker.reset}>继续编辑</ActionButton>
        {!pending && <ActionButton variant="outline" onClick={() => { setDirty(false); blocker.proceed(); }}>放弃并离开</ActionButton>}
      </WritingDialog>}
    </main>
  </OpsFrame>;
}
