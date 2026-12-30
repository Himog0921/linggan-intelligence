import { useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { ActionButton } from '../../../shared/ActionButton';
import { listAccounts } from './assetsApi';
import { identitySummary } from './assetsText';
import styles from './WritingAssets.module.css';
import { AccountPicker } from '../AccountPicker';
import { IdentityForm } from './IdentityForm';

export function AccountIdentity({ domainRef }: { domainRef: string }) {
  const client = useQueryClient();
  const [picked, setPicked] = useState<string>();
  const queryKey = ['creation-assets', 'accounts', domainRef];
  const accounts = useQuery({ queryKey, queryFn: ({ signal }) => listAccounts(domainRef, signal), retry: false, gcTime: 0 });
  const accountView = accounts.data?.find(row => row.accountRef === picked) ?? accounts.data?.[0];
  const refresh = () => { void client.invalidateQueries({ queryKey }); };
  if (accounts.isPending) return <p role="status">正在读取账号…</p>;
  return <section aria-label="账号身份">
    <div className={'ed-head ' + styles.account}>
      {accountView && <AccountPicker accounts={accounts.data!.map(row => ({ ref: row.accountRef, name: row.accountName }))}
        name={accountView.accountName} mark={Array.from(accountView.accountName)[0] ?? '号'} clearable={false}
        value={accountView.accountRef} onPick={ref => { if (ref) setPicked(ref); }} />}
      <span className="persona-state">{accountView ? `${identitySummary(accountView.identity)}${accountView.operatorName ? ` · 负责：${accountView.operatorName}` : ''}` : ''}</span>
    </div>
    {accounts.isError ? <p role="alert">账号读取失败，可以<ActionButton variant="quiet" onClick={() => void accounts.refetch()}>重试</ActionButton>。</p> : null}
    {accounts.isSuccess && !accounts.data?.length ? <p className="lib-empty">这个领域下没有可写稿的小红书账号（在用或养号中）。</p> : null}
    {accountView ? <IdentityForm key={`identity:${accountView.accountRef}:${accountView.identity?.revision ?? 0}`} accountRef={accountView.accountRef}
      accountName={accountView.accountName} identity={accountView.identity}
      onSaved={refresh}
      onStale={refresh} /> : null}
  </section>;
}
