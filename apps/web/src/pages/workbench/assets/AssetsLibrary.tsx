import { useState } from 'react';
import { PersonalCollection } from '../../writing/library';
import { WritingMethods } from '../../writing/methods/WritingMethods';
import { FactCardLibrary } from './FactCardLibrary';
import { SentenceLibrary } from './SentenceLibrary';
import { ExperienceLibrary } from './ExperienceLibrary';
import { StructuralTemplateLibrary } from './StructuralTemplateLibrary';
import { StyleLibrary } from './StyleLibrary';
import { AccountIdentity } from './AccountIdentity';
import type { AssetKind } from './assetKinds';
import styles from './WritingAssets.module.css';

const sections = [
  { label: '我的积累', tabs: [['collection','收藏与手记'], ['experience','经历']] },
  { label: '写法库', tabs: [['methods','我的写法'], ['template','样板库'], ['style','风格']] },
  { label: '产品与衔接', tabs: [['factCard','产品事实卡'], ['sentence','衔接句']] },
] as const;
const scopes: Partial<Record<AssetKind, string>> = { identity: 'persona', experience: 'experience', factCard: 'product' };
type Props = {
  domainRef: string; memberRef?: string; role?: string; initialKind?: AssetKind;
  onPendingChange?: (pending: boolean) => void; onDirtyChange?: (dirty: boolean) => void;
};
export function AssetsLibrary({ domainRef, memberRef, role = 'admin', initialKind = 'experience', onPendingChange, onDirtyChange }: Props) {
  const admin = role === 'admin';
  const [kind, setKind] = useState<AssetKind>(initialKind);
  const [pending, setPending] = useState(false);
  const [dirty, setDirty] = useState(false);
  const pass = {
    onDirtyChange(value: boolean) { setDirty(value); onDirtyChange?.(value); },
    onPendingChange(value: boolean) { setPending(value); onPendingChange?.(value); },
  };
  function choose(next: AssetKind) {
    if (kind === next || pending || (dirty && !window.confirm('当前内容尚未保存，切换会丢弃本页编辑。确定切换吗？'))) return;
    pass.onDirtyChange(false);
    setKind(next);
  }
  const current = sections.find(section => section.tabs.some(([type]) => type === kind));
  const sectionTabs = current?.tabs.filter(([type]) => admin || type === 'collection' || type === 'methods') ?? [];
  return <>
    <nav className={'asset-tabs ' + styles.nav} aria-label="资产类型">
      {sections.filter(section => admin || section.tabs[0][0] !== 'factCard').map(section =>
        <button key={section.label} type="button" aria-current={current === section ? 'page' : undefined}
          disabled={pending} onClick={() => { if (current !== section) choose(section.tabs[0][0]); }}>{section.label}</button>)}
      {admin && <button className={styles.settings} type="button" disabled={pending}
        aria-current={kind === 'identity' ? 'page' : undefined} onClick={() => choose('identity')}>账号身份</button>}
    </nav>
    <div className={styles.workspace + ' assets ' + (scopes[kind] ?? '')} key={kind}>
      <div className={'as-inner ' + styles.inner}>
        {sectionTabs.length > 1 && <div className={styles.subnav} role="group" aria-label={current?.label}>
          {sectionTabs.map(([value, label]) => <button type="button" key={value} disabled={pending}
            aria-pressed={kind === value} onClick={() => choose(value)}>{label}</button>)}
        </div>}
        {kind === 'collection' && memberRef && <PersonalCollection domain={domainRef} memberRef={memberRef} role={role} hideExperiences={admin} />}
        {kind === 'methods' && memberRef && <WritingMethods memberRef={memberRef} domain={domainRef} role={role} onDirty={pass.onDirtyChange} onPending={pass.onPendingChange} />}
        {admin && <>
          {kind === 'identity' && <AccountIdentity domainRef={domainRef} />}
          {kind === 'experience' && <ExperienceLibrary domainRef={domainRef} {...pass} />}
          {kind === 'factCard' && <FactCardLibrary />}
          {kind === 'sentence' && <SentenceLibrary />}
          {kind === 'template' && <StructuralTemplateLibrary domainRef={domainRef} {...pass} />}
          {kind === 'style' && <StyleLibrary domainRef={domainRef} {...pass} />}
        </>}
      </div>
    </div>
  </>;
}
