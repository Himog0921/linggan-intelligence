// Some XHS pages have already escaped the Chinese keyword before building the URL.
// Older local exports still contain that extra layer. Leave literal %, + and ASCII terms alone.
export function normalizeXhsKeyword(value) {
  const term = String(value ?? '').trim();
  if (!/%[c-f][0-9a-f]%[89ab][0-9a-f]/i.test(term)) return term;
  try {
    return decodeURIComponent(term).trim();
  } catch {
    return term;
  }
}

export function readXhsKeyword(params) {
  return normalizeXhsKeyword(params.get('keyword') || params.get('q'));
}
