import { useId } from "react";
import { c } from "./styles";

function sharedLink(text: string) {
  const urls = text.match(/https?:\/\/[^\s，。；！、【】（）《》]+/gi);
  return urls?.length === 1 ? urls[0] : text;
}

function profileKind(text: string) {
  if (!text.trim()) return "empty";
  if (!URL.canParse(text)) return "invalid";
  const url = new URL(text);
  if (!["http:", "https:"].includes(url.protocol) || url.username || url.password || url.port) return "invalid";
  if (/^(www\.)?xhslink\.(cn|com)$/.test(url.hostname) && url.pathname.length > 1) return "short";
  if (!/^(www\.)?xiaohongshu\.com$/.test(url.hostname)) return "invalid";
  if (/^\/user\/profile\/[a-f0-9]{24}\/?$/.test(url.pathname)) return "profile";
  if (/^\/(explore|discovery\/item)\//.test(url.pathname)) return "note";
  return "invalid";
}

export function AccountProfileField({ platform, value, saved, change, locked, name }: {
  platform: string; value: string; saved?: string | null;
  change: (value: string) => void; locked: boolean; name: string;
}) {
  const hint = useId();
  const accountHint = saved && value.trim() !== saved.trim()
    ? <span>请确认仍是同一账号。换用其他账号发布时，请新增或选择对应账号，保留原账号的主页和历史记录。</span>
    : null;
  if (platform !== "xhs") return <div className={c("ops-profile-field")}><label>主页链接<input aria-describedby={hint} type={saved === undefined ? "url" : "text"} inputMode="url" maxLength={4096}
    value={value} onChange={e => change(e.target.value)} disabled={locked}/></label>
    <div id={hint} className={c("ops-note")} aria-live="polite">{accountHint}</div>
  </div>;
  const kind = profileKind(value);
  // Existing imported links must not prevent a device-only edit.
  const invalid = (kind === "invalid" || kind === "note") && value !== saved;
  const error = "请输入小红书个人主页链接或主页分享短链。";
  return <div className={c("ops-profile-field")}>
    <label>主页链接<input type="text" inputMode="url" maxLength={4096}
      placeholder="粘贴个人主页链接或分享文案" aria-describedby={hint}
      ref={input => { input?.setCustomValidity(invalid ? error : ""); }}
      aria-invalid={invalid} disabled={locked} value={value}
      onPaste={event => {
        const text = event.clipboardData.getData("text");
        if (!text.match(/https?:\/\//i)) return;
        event.preventDefault();
        change(sharedLink(text));
      }}
      onChange={e => change(sharedLink(e.target.value))} /></label>
    <div id={hint} className={c("ops-note")} aria-live="polite">
      {accountHint}
      {kind === "note" && <span>这是笔记链接，请先点作者头像进入个人主页。</span>}
      {invalid && <span role="alert">{error}</span>}
      {kind === "profile" ? <>
        <a href={value} target="_blank" rel="noopener noreferrer">打开主页核对</a>
        {" · 请确认昵称与「" + (name.trim() || "当前账号") + "」一致。"}
      </> : kind === "short" ? "保存时会展开短链，只有指向个人主页才能通过校验。"
        : "小红书 → 我的 → 分享主页 → 复制链接。同一账号只需补一次。"}
    </div>
  </div>;
}
