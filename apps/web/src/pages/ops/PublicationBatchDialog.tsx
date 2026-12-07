import { useId, type FormEventHandler, type ReactNode } from "react";
import { IntelligenceIcon } from "../../shared/IntelligenceIcon";
import type { Publication } from "./api";
import { platformLabel, publicationBatchTitle } from "./format";
import styles from "./PublicationBatchDialog.module.css";
import { Dialog } from "./ui";

export function PublicationBatchDialog({
  title, description, onClose, closeDisabled, onSubmit, controls, status, actions, children, wide,
}: {
  title: string;
  description: string;
  onClose: () => void;
  closeDisabled?: boolean;
  onSubmit?: FormEventHandler<HTMLFormElement>;
  controls?: ReactNode;
  status?: ReactNode;
  actions: ReactNode;
  children: ReactNode;
  wide?: boolean;
}) {
  const titleId = useId();
  return <Dialog title={titleId} className={wide ? `${styles.dialog} ${styles.wide}` : styles.dialog} onClose={onClose}>
    <form className={styles.form} onSubmit={onSubmit} noValidate>
      <header className={styles.header}>
        <div>
          <h2 id={titleId}>{title}</h2>
          <p>{description}</p>
        </div>
        <button type="button" className={styles.close} aria-label="关闭弹窗" disabled={closeDisabled} onClick={onClose}>
          <IntelligenceIcon name="close" size={16} />
        </button>
      </header>
      <div className={styles.workspace}>
        {controls}
        <div className={styles.scroll}>{children}</div>
      </div>
      <footer className={styles.footer}>
        <div className={styles.status}>{status}</div>
        <div className={styles.actions}>{actions}</div>
      </footer>
    </form>
  </Dialog>;
}

export function PublicationIdentity({ item }: { item: Publication }) {
  const title = publicationBatchTitle(item);
  return <div className={styles.identity}>
    <span className={styles.title} title={title}>{title}</span>
    <span className={styles.meta}>{item.account?.name || "账号未知"} · {platformLabel[item.platform]}</span>
  </div>;
}
