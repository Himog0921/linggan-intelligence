export const PUBLIC_BROWSER_ORIGIN = typeof __LINGGAN_PUBLIC_BROWSER_ORIGIN__ === 'string'
  ? __LINGGAN_PUBLIC_BROWSER_ORIGIN__
  : '';
export const BROWSER_API = '/api/browser/v1';
export const LINGGAN_ORIGIN = PUBLIC_BROWSER_ORIGIN || 'http://localhost:3001';
