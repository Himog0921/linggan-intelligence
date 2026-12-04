import { Component, type ReactNode } from 'react';
import { ActionButton } from '../shared/ActionButton';

export function PageLoadFailure({ preserveEditor = false }: { preserveEditor?: boolean }) {
  return <section role="alert">
    <p>页面内容未能载入，请检查网络或重新加载页面。</p>
    {preserveEditor && <p>可以切回正文或画布保存编辑，再重新加载。</p>}
    <ActionButton variant="outline" onClick={() => window.location.reload()}>重新加载页面</ActionButton>
  </section>;
}

export class MaterialDeskLoadBoundary extends Component<{ children: ReactNode }, { failed: boolean }> {
  override state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  override render() {
    return this.state.failed ? <PageLoadFailure preserveEditor /> : this.props.children;
  }
}
