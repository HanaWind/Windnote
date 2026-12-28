import type { Page } from './models';

type Request = { result: Promise<Page>; expires: number };

// Scope this cache to one signed-in session. A manual refresh replaces its
// predecessor, so a late failure must never evict the newer response.
export function catalogCache(limit = 16, ttl = 45_000) {
  const pages = new Map<string, Request>();
  // Expired promise results otherwise keep entire pages alive when the
  // listener stops browsing. One timer covers the whole session.
  let timer: number | undefined;
  function expire() {
    timer = undefined;
    const now = Date.now();
    let next = Infinity;
    for (const [key, page] of pages) {
      if (page.expires <= now) pages.delete(key);
      else next = Math.min(next, page.expires);
    }
    if (next < Infinity) timer = window.setTimeout(expire, next - now);
  }
  return {
    clear() {
      pages.clear();
      if (timer !== undefined) window.clearTimeout(timer);
      timer = undefined;
    },
    get(key: string, fetchPage: () => Promise<Page>, refresh = false): Promise<Page> {
      let request = pages.get(key);
      pages.delete(key);
      if (refresh || !request || request.expires <= Date.now()) {
        const entry: Request = { result: fetchPage(), expires: Infinity };
        function forget() {
          if (pages.get(key) === entry) pages.delete(key);
        }
        entry.result.then((page) => {
          if (!page.items.length || page.limited) forget();
          else if (pages.get(key) === entry) {
            entry.expires = Date.now() + ttl;
            if (timer === undefined && typeof window !== 'undefined') timer = window.setTimeout(expire, ttl);
          }
        }, forget);
        request = entry;
      }
      pages.set(key, request);
      if (pages.size > limit) pages.delete(pages.keys().next().value!);
      return request.result;
    },
  };
}
