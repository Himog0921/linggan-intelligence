import type { ComponentPropsWithRef } from 'react';
import styles from './ActionButton.module.css';
import { actionClassName } from './actionClassName';

import type { ActionSize, ActionVariant } from './lidsComponents.generated';
export type { ActionSize, ActionVariant } from './lidsComponents.generated';
export interface ActionButtonProps extends ComponentPropsWithRef<'button'> {
  variant?: ActionVariant;
  /** compact 用于卡片、列表和侧栏等密集区域；弹窗、表单和页面级动作保持 default。 */
  size?: ActionSize;
  busy?: boolean;
}

/** The V8 action family is opt-in; navigational and selection surfaces stay separate. */
export function ActionButton({ variant = 'outline', size = 'default', busy = false, disabled, className, children,
  type = 'button', 'aria-busy': ariaBusy, ...props }: ActionButtonProps) {
  const loading = busy || variant === 'loading';
  return <button {...props} type={type} className={[actionClassName(variant, size), className].filter(Boolean).join(' ')}
    data-action-button="v8" data-lids-component="C09" data-variant={variant} data-size={size === 'compact' ? size : undefined} data-loading={loading ? '' : undefined}
    aria-busy={loading ? true : ariaBusy} disabled={disabled || loading}>
    {loading && <span className={styles.cells} aria-hidden="true"><i/><i/><i/><i/></span>}
    <span className={styles.label}>{children}</span>
  </button>;
}
