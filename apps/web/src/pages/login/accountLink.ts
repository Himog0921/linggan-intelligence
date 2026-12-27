export function fragmentToken(hash: string) {
  return new URLSearchParams(hash.startsWith('#') ? hash.slice(1) : hash).get('token') || '';
}

export function hasMemberRef(value: unknown) {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return false;
  const member = (value as { member?: unknown }).member;
  return typeof member === 'object' && member !== null && !Array.isArray(member)
    && typeof (member as { ref?: unknown }).ref === 'string';
}
