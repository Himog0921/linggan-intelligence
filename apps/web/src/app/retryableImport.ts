// A failed module fetch can stay in the browser's module map for the page's
// lifetime. On explicit retry, reuse Vite's hashed local entry under a fresh URL.
export function retryableImport<T>(name: string, load: () => Promise<T>) {
  let attempt = 0;
  let loaded: Promise<T> | undefined;
  function retry(): Promise<T> {
    const base = new URL(import.meta.env.BASE_URL, location.origin);
    const pattern = new RegExp(`^${name}-[\\w-]+\\.js$`);
    for (const link of document.querySelectorAll<HTMLLinkElement>('link[rel="modulepreload"]')) {
      if (!link.href.startsWith(base.href) || !pattern.test(link.href.slice(base.href.length))) continue;
      const url = new URL(link.href);
      url.searchParams.set('retry', String(attempt));
      return import(/* @vite-ignore */ url.href);
    }
    return load();
  }
  return () => {
    loaded ??= (attempt ? retry() : load()).catch((error: unknown) => {
      attempt++;
      loaded = undefined;
      throw error;
    });
    return loaded;
  };
}
