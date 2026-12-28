// Local tracks keep their compressed JPEG data URI. Remote pictures keep only
// the displayed crop, never the provider's potentially large original image.
export type ArtKey = string | number;
export type Art = ImageBitmap | string;
type Consumer = (picture: Art | undefined) => void;

function weight(value: Art | undefined) {
  if (!value) return 0;
  return typeof value === 'string' ? value.length * 2 : value.width * value.height * 4;
}

function release(value: Art | undefined) {
  if (value && typeof value !== 'string') value.close();
}

export function createArtCache(load: (key: ArtKey) => Promise<Art>, budget = 3584 * 1024) {
  const cache = new Map<ArtKey, { value?: Art; retryAt: number }>();
  const pending = new Map<ArtKey, Set<Consumer>>();
  const queue = new Set<ArtKey>();
  let bytes = 0;
  let active = 0;

  function settle(key: ArtKey, picture?: Art) {
    const waiting = pending.get(key);
    pending.delete(key);
    active--;
    // Consumers draw synchronously so eviction can close the bitmap immediately.
    for (const receive of waiting ?? []) receive(picture);
    const size = weight(picture);
    if (size <= budget) {
      cache.set(key, { value: picture, retryAt: Date.now() + 15000 });
      bytes += size;
      for (const [id, entry] of cache) {
        if (bytes <= budget && cache.size <= 256) break;
        cache.delete(id);
        bytes -= weight(entry.value);
        release(entry.value);
      }
    } else release(picture);
    start();
  }

  function start() {
    // Bound simultaneous downloads, decodes and SQLite reads while flinging lists.
    while (active < 2 && queue.size) {
      const key = queue.values().next().value!;
      queue.delete(key);
      active++;
      void load(key).then(
        (value) => settle(key, value),
        () => settle(key),
      );
    }
  }

  // A disappearing virtual row stops listening. If it was the last subscriber
  // and no request has started, drop the job before it can hit the network.
  return function subscribe(key: ArtKey, receive: Consumer, cachedOnly = false) {
    const found = cache.get(key);
    if (found) {
      cache.delete(key);
      if (found.value || found.retryAt > Date.now()) {
        cache.set(key, found);
        receive(found.value);
        return () => {};
      }
    }
    if (cachedOnly) return undefined;
    let group = pending.get(key);
    if (!group) {
      group = new Set<Consumer>();
      pending.set(key, group);
      queue.add(key);
    }
    group.add(receive);
    start();
    return () => {
      group.delete(receive);
      if (!group.size && queue.delete(key)) pending.delete(key);
    };
  };
}

export async function preview(url: string) {
  const image = new Image();
  image.referrerPolicy = 'no-referrer';
  image.decoding = 'async';
  const timeout = window.setTimeout(() => image.removeAttribute('src'), 12000);
  try {
    image.src = url;
    await image.decode();
    const square = Math.min(image.naturalWidth, image.naturalHeight);
    // Row thumbnails occupy at most 52 CSS pixels. Retain the higher
    // resolution for playlist headers and the full-screen record.
    const limit = url.includes('T002R500x500') ? 500 : url.includes('T002R150x150') ? 88 : 112;
    const edge = Math.min(square, limit);
    return await createImageBitmap(
      image,
      Math.floor((image.naturalWidth - square) / 2),
      Math.floor((image.naturalHeight - square) / 2),
      square,
      square,
      { resizeWidth: edge, resizeHeight: edge, resizeQuality: 'high' },
    );
  } finally {
    window.clearTimeout(timeout);
  }
}
