<script lang="ts">
  import { ListMusic } from '@lucide/svelte';
  import Artwork from './Artwork.svelte';
  let {
    url,
    fallback,
    name,
    size = 68,
  }: { url?: string; fallback?: string; name: string; size?: number } = $props();
  let source = $derived(url || fallback);
  let color = $derived(Array.from(name).reduce((s, c) => ((s * 31) % 360) + c.charCodeAt(0), 40) % 360);
</script>

<span style:--size={size + 'px'} style:--hue={color} aria-hidden="true">
  <Artwork {source} {fallback} immediate={size >= 68}>
    <ListMusic size={Math.round(size * 0.48)} />
  </Artwork>
</span>

<style>
  span {
    position: relative;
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
</style>
