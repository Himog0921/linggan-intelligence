import { Component, type ReactNode } from 'react';
import { ActionButton } from '../shared/ActionButton';
import styles from './PageLoadFailure.module.css';

interface PageLoadFailureProps {
  preserveEditor?: boolean;
  panelName?: string;
  onRetry?: () => void;
}

export function PageLoadFailure({
  preserveEditor = false,
  panelName,
  onRetry,
}: PageLoadFailureProps) {
  return (
    <section role="alert" className={styles.panel}>
      <p className={styles.message}>
        {panelName
          ? `「${panelName}」暂时未能显示，页面其余部分仍可正常使用。`
          : '页面内容未能载入，请检查网络或重新加载页面。'}
      </p>
      {preserveEditor && (
        <p className={styles.message}>可以切回正文或画布保存编辑，再重新加载。</p>
      )}
      <div className={styles.actions}>
        {onRetry && (
          <ActionButton variant="outline" onClick={onRetry}>
            重试显示
          </ActionButton>
        )}
        <ActionButton variant="outline" onClick={() => window.location.reload()}>
          重新加载页面
        </ActionButton>
      </div>
    </section>
  );
}

interface PanelLoadBoundaryProps {
  children: ReactNode;
  panelName?: string;
  preserveEditor?: boolean;
  resetKey?: string | number | null;
  onRetry?: () => void;
}

interface PanelLoadBoundaryState {
  failed: boolean;
  lastResetKey: string | number | null | undefined;
}

export class PanelLoadBoundary extends Component<
  PanelLoadBoundaryProps,
  PanelLoadBoundaryState
> {
  override state: PanelLoadBoundaryState = {
    failed: false,
    lastResetKey: this.props.resetKey,
  };

  static getDerivedStateFromError(): Partial<PanelLoadBoundaryState> {
    return { failed: true };
  }

  static getDerivedStateFromProps(
    props: PanelLoadBoundaryProps,
    state: PanelLoadBoundaryState,
  ): Partial<PanelLoadBoundaryState> | null {
    if (props.resetKey !== state.lastResetKey) {
      return { failed: false, lastResetKey: props.resetKey };
    }
    return null;
  }

  private readonly retry = () => {
    this.props.onRetry?.();
    this.setState({ failed: false });
  };

  override render() {
    return this.state.failed ? (
      <PageLoadFailure
        preserveEditor={this.props.preserveEditor}
        panelName={this.props.panelName}
        onRetry={this.retry}
      />
    ) : (
      this.props.children
    );
  }
}

export function MaterialDeskLoadBoundary({
  children,
  resetKey,
}: {
  children: ReactNode;
  resetKey?: string | number | null;
}) {
  return (
    <PanelLoadBoundary preserveEditor resetKey={resetKey}>
      {children}
    </PanelLoadBoundary>
  );
}
