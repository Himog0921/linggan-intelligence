import styles from './ActionButton.module.css';
import type { ActionSize, ActionVariant } from './lidsComponents.generated';

/** C09 的类名组合；链接形态的动作（如“打开草稿”）复用同一套变体与尺寸。 */
export function actionClassName(variant: ActionVariant = 'outline', size: ActionSize = 'default'): string {
  return [styles.action, styles[variant === 'loading' ? 'outline' : variant], size === 'compact' ? styles.compact : null].filter(Boolean).join(' ');
}
