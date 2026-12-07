import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { IntelligenceIcon, type IntelligenceIconName } from "../../shared/IntelligenceIcon";
import css from "./RowActions.module.css";

/** 台账行内操作：固定槽位右对齐，缺少「更多」时保留空位，让同名操作在每一行对齐（OPS-ROW-ACTION-001）。 */
export type RowAction = {
  key: string;
  label: string;
  icon?: IntelligenceIconName | "transfer" | "assign" | "trash";
  onClick?: () => void;
  tone?: "cta" | "danger";
  disabled?: boolean;
  title?: string;
};
export type RowMenuItem = {
  key: string;
  label: string;
  description?: string;
  icon?: IntelligenceIconName;
  tone?: "danger";
  onSelect?: () => void;
  href?: string;
};

const glyphs: Record<"transfer" | "assign" | "more" | "trash", ReactNode> = {
  transfer: <><path d="M4 8h14l-3.5-3.5" /><path d="M20 16H6l3.5 3.5" /></>,
  assign: <><circle cx="10" cy="8" r="3.5" /><path d="M3.5 20c.8-3.6 3.3-5.5 6.5-5.5s5.7 1.9 6.5 5.5" /><path d="M19 8v6M16 11h6" /></>,
  trash: <path d="M5 7h14M9 7V4.75h6V7M7 7l.75 12h8.5L17 7M10 10.5v5M14 10.5v5" />,
  more: <><circle cx="5" cy="12" r="1.2" /><circle cx="12" cy="12" r="1.2" /><circle cx="19" cy="12" r="1.2" /></>,
};
function Glyph({ name }: { name: RowAction["icon"] | "more" }) {
  if (!name) return null;
  if (name === "transfer" || name === "assign" || name === "more" || name === "trash")
    return <svg className={css.icon} viewBox="0 0 24 24" aria-hidden="true" focusable="false">{glyphs[name]}</svg>;
  return <IntelligenceIcon name={name} className={css.icon} />;
}

/** reserve=false 用于整列都不会有「更多」的台账，避免右侧留空。 */
export function RowActions({ label, actions, menu = [], reserve = true, iconOnly = false }: { label: string; actions: RowAction[]; menu?: RowMenuItem[]; reserve?: boolean; iconOnly?: boolean }) {
  const solo = actions.length === 1 && actions[0]?.tone === "cta" && menu.length === 0;
  return <div className={css.cell} role="group" aria-label={label}>
    {actions.length || menu.length ? <div className={css.group} data-icons={iconOnly || undefined} data-cta={solo || undefined} data-disabled={actions.length > 0 && actions.every(a => a.disabled) && !menu.length || undefined}>
      {actions.map(action => <button key={action.key} type="button" className={css.action} data-tone={action.tone}
        disabled={action.disabled} aria-label={iconOnly ? action.label : undefined} title={action.title ?? (iconOnly ? action.label : undefined)} onClick={action.onClick}>
        <Glyph name={action.icon} />{iconOnly ? null : action.label}
      </button>)}
      {menu.length ? <More label={label} items={menu} /> : null}
    </div> : null}
    {reserve && !menu.length ? <span className={css.reserve} aria-hidden="true" /> : null}
  </div>;
}

function More({ label, items }: { label: string; items: RowMenuItem[] }) {
  const [open, setOpen] = useState(false);
  const id = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    panel.current?.querySelector<HTMLElement>("[role=menuitem]")?.focus();
    const away = (event: PointerEvent) => {
      if (!panel.current?.contains(event.target as Node) && !trigger.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("pointerdown", away);
    return () => document.removeEventListener("pointerdown", away);
  }, [open]);
  const close = () => { setOpen(false); trigger.current?.focus(); };
  return <span className={css.moreWrap}>
    <button ref={trigger} type="button" className={css.more} aria-label={`${label}：更多操作`} aria-haspopup="menu"
      aria-expanded={open} aria-controls={open ? id : undefined} onClick={() => setOpen(value => !value)}>
      <Glyph name="more" />
    </button>
    {open ? <div ref={panel} id={id} role="menu" aria-label={`${label}：更多操作`} className={css.menu}
      onKeyDown={event => {
        const entries = [...(panel.current?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? [])];
        const at = entries.indexOf(document.activeElement as HTMLElement);
        if (event.key === "Escape") { event.preventDefault(); close(); }
        else if (event.key === "Tab") setOpen(false);
        else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
          event.preventDefault();
          entries[(at + (event.key === "ArrowDown" ? 1 : -1) + entries.length) % entries.length]?.focus();
        }
      }}>
      {items.map(item => {
        const body = <><Glyph name={item.icon} /><span><strong>{item.label}</strong>{item.description ? <small>{item.description}</small> : null}</span></>;
        return item.href
          ? <a key={item.key} role="menuitem" href={item.href} className={css.item} data-tone={item.tone} onClick={() => setOpen(false)}>{body}</a>
          : <button key={item.key} type="button" role="menuitem" className={css.item} data-tone={item.tone}
            onClick={() => { close(); item.onSelect?.(); }}>{body}</button>;
      })}
    </div> : null}
  </span>;
}
