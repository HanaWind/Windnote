<script lang="ts">
  import { UserRound } from '@lucide/svelte';
  let { url, name, size = 28 }: { url: string; name: string; size?: number } = $props();
  let failed = $state('');
  let initial = $derived(Array.from(name.trim())[0]?.toUpperCase());
</script>

<span class="avatar" aria-hidden="true" style:--size={size + 'px'}>
  {#if url && failed !== url}
    <img src={url} alt="" referrerpolicy="no-referrer" onerror={() => (failed = url)} />
  {:else if initial}
    {initial}
  {:else}
    <UserRound size={Math.round(size * 0.55)} />
  {/if}
</span>

<style>
  .avatar {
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
  img {
    height: 100%;
    width: 100%;
    object-fit: cover;
    display: block;
  }
</style>
