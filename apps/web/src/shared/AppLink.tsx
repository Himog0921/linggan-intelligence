import type { ComponentPropsWithoutRef, MouseEvent } from 'react';
import { useInRouterContext, useNavigate } from 'react-router';

function isModifiedEvent(event: MouseEvent<HTMLAnchorElement>) {
  return event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey;
}

function isInternalPath(href: string | undefined): href is string {
  return typeof href === 'string' && href.startsWith('/') && !href.startsWith('//');
}

function RouterAwareLink({
  href,
  onSelect,
  onClick,
  ...props
}: ComponentPropsWithoutRef<'a'> & { onSelect?: () => void }) {
  const navigate = useNavigate();
  const handleClick = (event: MouseEvent<HTMLAnchorElement>) => {
    onClick?.(event);
    if (
      event.defaultPrevented ||
      isModifiedEvent(event) ||
      props.target === '_blank' ||
      props.download !== undefined
    ) {
      return;
    }
    if (onSelect) {
      event.preventDefault();
      onSelect();
      return;
    }
    if (isInternalPath(href)) {
      event.preventDefault();
      void navigate(href);
    }
  };
  return <a href={href} onClick={handleClick} {...props} />;
}

/**
 * 保留原生 `<a href>` 语义（右键复制、书签、修饰键新标签页、无 Router 单测兼容），
 * 在 React Router 上下文内普通左键点击走站内客户端导航，不触发整页重载。
 */
export function AppLink({
  href,
  onSelect,
  onClick,
  ...props
}: ComponentPropsWithoutRef<'a'> & { onSelect?: () => void }) {
  const inRouter = useInRouterContext();
  if (inRouter) {
    return <RouterAwareLink href={href} onSelect={onSelect} onClick={onClick} {...props} />;
  }
  const handleClick = (event: MouseEvent<HTMLAnchorElement>) => {
    onClick?.(event);
    if (event.defaultPrevented || !onSelect || isModifiedEvent(event)) return;
    event.preventDefault();
    onSelect();
  };
  return <a href={href} onClick={handleClick} {...props} />;
}
