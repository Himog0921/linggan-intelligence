import styles from "./Topics.module.css";
export function c(...names: string[]) {
  if (names.length === 1 && !/\s/.test(names[0]!)) return styles[names[0]!] || names[0]!;
  return names
    .flatMap((value) => value.split(/\s+/))
    .filter(Boolean)
    .map((name) => styles[name] || name)
    .join(" ");
}
