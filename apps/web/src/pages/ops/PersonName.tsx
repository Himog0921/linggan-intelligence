import portraits from "./ops-member-avatars.webp";
import css from "./PersonName.module.css";

function portraitIndex(identity: string) {
  let hash = 2166136261;
  for (const char of identity) hash = Math.imul(hash ^ char.codePointAt(0)!, 16777619);
  return (hash >>> 0) % 16;
}

export function PersonName({ name, memberRef }: { name: string; memberRef?: string | null }) {
  const index = portraitIndex(memberRef || name);
  return <span className={css.person}>
    <span className={css.portrait} aria-hidden="true" style={{
      backgroundImage: `url(${portraits})`,
      backgroundPosition: `${(index % 4) * 100 / 3}% ${Math.floor(index / 4) * 100 / 3}%`,
    }} />
    <span className={css.name} title={name}>{name}</span>
  </span>;
}
