<script lang="ts">
  import { ListMusic } from '@lucide/svelte';
  let {
    url,
    fallback,
    name,
    size = 68,
  }: { url?: string; fallback?: string; name: string; size?: number } = $props();
  let failed = $state<string[]>([]);
  let source = $derived([url, fallback].find((item) => item && !failed.includes(item)));
  let color = $derived(Array.from(name).reduce((s, c) => ((s * 31) % 360) + c.charCodeAt(0), 40) % 360);
</script>

<span style:--size={size + 'px'} style:--hue={color} aria-hidden="true">
  {#if source}<img
      src={source}
      alt=""
      loading="lazy"
      decoding="async"
      referrerpolicy="no-referrer"
      draggable="false"
      onerror={(event) => (failed = [...failed, event.currentTarget.getAttribute('src') || ''])}
    />{:else}<ListMusic size={Math.round(size * 0.48)} />{/if}
</span>

<style>
  span {
    width: var(--size);
    height: var(--size);
    border-radius: 24%;
    flex: none;
    overflow: hidden;
    display: grid;
    place-items: center;
    background: linear-gradient(135deg, hsl(var(--hue) 40% 39%), hsl(calc(var(--hue) + 43) 54% 68%));
    color: white;
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
</style>
