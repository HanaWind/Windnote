<script module lang="ts">
  import { api } from './bridge';
  import { createArtCache, preview, type Art, type ArtKey } from './artwork';

  const subscribe = createArtCache((key) => (typeof key === 'number' ? api.cover(key) : preview(key)));

  // A single observer serves the playlist sidebar, virtual rows and the player.
  const visible = new WeakMap<Element, (inView: boolean) => void>();
  const observer = new IntersectionObserver(
    (changes) => {
      for (const item of changes) visible.get(item.target)?.(item.isIntersecting);
    },
    { rootMargin: '42px' },
  );
</script>

<script lang="ts">
  import type { Snippet } from 'svelte';
  let {
    source,
    fallback,
    children,
    immediate = false,
  }: {
    source?: ArtKey;
    fallback?: string;
    children: Snippet;
    immediate?: boolean;
  } = $props();
  let local = $state('');
  let ready = $state(false);

  function display(canvas: HTMLCanvasElement) {
    const key = source!;
    const alternate = fallback;
    let cancel: (() => void) | undefined;
    let cancelAlternate: (() => void) | undefined;

    function paint(value?: Art) {
      if (!value) return;
      if (typeof value === 'string') {
        local = value;
      } else {
        canvas.width = value.width;
        canvas.height = value.height;
        const paint = canvas.getContext('2d');
        if (paint) {
          paint.drawImage(value, 0, 0);
          ready = true;
        }
      }
    }
    function clear() {
      cancel?.();
      cancelAlternate?.();
      cancel = cancelAlternate = undefined;
      local = '';
      ready = false;
      canvas.width = canvas.height = 0;
    }
    // A warm primary or fallback paints in the same frame as the panel.
    // A miss still waits for visibility, including off-screen sidebar rows.
    if (immediate) {
      let hit = false;
      cancel = subscribe(
        key,
        (value) => {
          hit = !!value;
          paint(value);
        },
        true,
      );
      if (!hit && alternate && alternate !== key) {
        // Paint a warm secondary while waiting for the primary. A cached
        // negative primary must not suppress a cold secondary lookup.
        const cached = subscribe(alternate, paint, true);
        if (cancel) cancel = cached;
      }
    }
    visible.set(canvas, (inView) => {
      if (!inView) clear();
      else if (!cancel) {
        cancel = subscribe(key, (value) => {
          if (!value && alternate && alternate !== key) cancelAlternate = subscribe(alternate, paint);
          else paint(value);
        });
      }
    });
    observer.observe(canvas);
    return () => {
      observer.unobserve(canvas);
      visible.delete(canvas);
      clear();
    };
  }
</script>

{#if !ready}{@render children()}{/if}
{#if source !== undefined}
  <canvas width="0" height="0" aria-hidden="true" {@attach display}></canvas>
  {#if local}<img src={local} alt="" decoding="async" draggable="false" onload={() => (ready = true)} />{/if}
{/if}

<style>
  canvas,
  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    pointer-events: none;
    border-radius: inherit;
  }
</style>
