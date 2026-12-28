<script lang="ts">
  import { UserRound } from '@lucide/svelte';
  import Artwork from './Artwork.svelte';
  let { url, name, size = 28 }: { url: string; name: string; size?: number } = $props();
  let initial = $derived(Array.from(name.trim())[0]?.toUpperCase());
</script>

<span class="avatar" aria-hidden="true" style:--size={size + 'px'}>
  <Artwork source={url || undefined}>
    {#if initial}
      {initial}
    {:else}
      <UserRound size={Math.round(size * 0.55)} />
    {/if}
  </Artwork>
</span>

<style>
  .avatar {
    position: relative;
    height: var(--size);
    width: var(--size);
    border-radius: 50%;
    flex: none;
    background: var(--accent);
    color: var(--on);
    display: grid;
    place-items: center;
    font-size: calc(var(--size) * 0.47);
    font-weight: 600;
    overflow: hidden;
  }
</style>
