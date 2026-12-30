import { useRef, useState } from 'react';
import { Link } from 'react-router';
import { ActionButton } from '../../shared/ActionButton';
import { NativePublicationDialog } from '../ops/NativePublicationDialog';
import { creationPublicationHref, type Account } from '../ops/api';
import { OpsConfirmDialog } from '../ops/ui';

type SavedDraft = {
  revisionId: string;
  title: string;
  account: Pick<Account, 'ref' | 'name' | 'platform'> | null;
};

export function CreationPublicationButton({ workId, domainRef, disabled, saveCurrent, onRegistered, existingVersion = false }: {
  workId: string;
  domainRef: string;
  disabled?: boolean;
  existingVersion?: boolean;
  saveCurrent: () => Promise<SavedDraft>;
  onRegistered?: () => void;
}) {
  const [draft, setDraft] = useState<SavedDraft | null>(null);
  const [publicationRef, setPublicationRef] = useState<string | null>(null);
  const [message, setMessage] = useState('');
  const [saving, setSaving] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const savingDraft = useRef(false);

  async function open() {
    if (savingDraft.current) return;
    savingDraft.current = true;
    setSaving(true);
    setMessage('');
    try {
      const saved = await saveCurrent();
      if (!saved.account) {
        setMessage('请先为稿件选择发布账号。');
        return;
      }
      setDraft(saved);
    } catch {
      setMessage('稿件保存未完成。请重试。');
    } finally {
      savingDraft.current = false;
      setSaving(false);
    }
  }

  return <>
    <ActionButton variant="quiet" disabled={disabled || saving} onClick={() => setConfirming(true)}>
      {saving ? '正在保存稿件…' : '登记发布'}
    </ActionButton>
    {message ? <span role="status">{message}</span> : null}
    {publicationRef ? <Link to={creationPublicationHref(domainRef, publicationRef)}>查看发布记录</Link> : null}
    {confirming ? <OpsConfirmDialog title="从稿件登记发布" confirmLabel={existingVersion ? '用已保存版本打开登记表' : '保存版本并打开登记表'} onCancel={() => setConfirming(false)} onConfirm={() => {
      setConfirming(false);
      if (!disabled) void open();
    }}>
      {existingVersion ? '沿用稿件已保存的版本，不会新建版本。' : '先保存当前稿件版本，再打开发布登记表。'}
      填好链接和日期并提交后，才会创建发布记录。
    </OpsConfirmDialog> : null}
    {draft?.account ? <NativePublicationDialog
      accounts={[draft.account]}
      close={() => setDraft(null)}
      draft={{ workId, expectedRevision: draft.revisionId, title: draft.title, onRegistered: ref => {
        setPublicationRef(ref);
        setMessage('发布已登记。');
        onRegistered?.();
      } }}
    /> : null}
  </>;
}
