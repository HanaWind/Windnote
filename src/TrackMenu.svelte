<script lang="ts">
  import { tick, onMount } from 'svelte';
  import { scrollList } from './scroll';
  import {
    Play,
    Pause,
    ListEnd,
    ListPlus,
    FileAudio,
    FolderOpen,
    Heart,
    Download,
    ListMinus,
    Trash2,
    StepForward,
    ChevronRight,
  } from '@lucide/svelte';
  import { t, artistName } from './i18n.svelte';
  import { reveal } from './motion';
  import type { MenuTarget } from './models';
  import Cover from './Cover.svelte';
  let {
    target,
    playing,
    inList,
    queued,
    active,
    action,
    close,
  }: {
    target: MenuTarget;
    playing: boolean;
    inList: boolean;
    queued: boolean;
    active: boolean;
    action: (name: string) => void;
    close: () => void;
  } = $props();
  let item = $derived(target.item);
  let menu: HTMLElement;
  let x = $state(0),
    y = $state(0),
    placed = $state(false);
  function buttons() {
    return [...menu.querySelectorAll<HTMLButtonElement>('button:enabled')];
  }
  function key(event: KeyboardEvent) {
    const entries = buttons();
    const index = entries.indexOf(document.activeElement as HTMLButtonElement);
    if (event.key === 'Escape' || event.key === 'Tab') {
      event.preventDefault();
      const anchor = target.anchor;
      close();
      anchor?.focus({ preventScroll: true });
      return;
    }
    if (!['ArrowUp', 'ArrowDown', 'End', 'Home'].includes(event.key)) return;
    event.preventDefault();
    const next =
      event.key === 'Home'
        ? 0
        : event.key === 'End'
          ? entries.length - 1
          : (index + (event.key === 'ArrowDown' ? 1 : -1) + entries.length) % entries.length;
    entries[next]?.focus();
  }
  onMount(() => {
    let cancelled = false;
    void tick().then(() => {
      if (cancelled) return;
      x = Math.min(Math.max(8, target.x + 3), innerWidth - menu.offsetWidth - 8);
      y = Math.min(Math.max(8, target.y + 4), innerHeight - menu.offsetHeight - 8);
      placed = true;
      return tick().then(() => {
        if (!cancelled) buttons()[0]?.focus({ preventScroll: true });
      });
    });
    return () => {
      cancelled = true;
    };
  });
</script>

<svelte:window onkeydown={key} onblur={close} onresize={close} />
<button
  class="backdrop"
  aria-label={t('dismiss')}
  tabindex="-1"
  onclick={close}
  oncontextmenu={(e) => {
    e.preventDefault();
    close();
  }}
></button>
<div
  class="actions-menu"
  {@attach scrollList}
  role="menu"
  aria-label={t('songMenu')}
  bind:this={menu}
  style:left={x + 'px'}
  style:top={y + 'px'}
  style:visibility={placed ? 'visible' : 'hidden'}
  in:reveal={{ dy: 6, scale: 0.965, duration: 220 }}
>
  <header aria-hidden="true">
    <Cover track={item} size={36} /><span class="stack grow">
      <strong class="ellipsis">{item.title}</strong><small class="ellipsis">
        {artistName(item.artist)}
      </small>
    </span>
  </header>
  <button role="menuitem" onclick={() => action('play')}>
    {#if playing}<Pause size={16} />{t('pause')}{:else}<Play size={16} />{t('play')}{/if}
  </button>
  <button role="menuitem" disabled={active} onclick={() => action('next')}>
    <StepForward size={16} />{t('playNext')}
  </button>
  <button
    role="menuitem"
    disabled={queued}
    title={queued ? t('inQueue') : undefined}
    onclick={() => action('enqueue')}
  >
    <ListEnd size={16} />{t('enqueue')}
  </button>
  <hr />
  <button role="menuitem" onclick={() => action('list')}>
    <ListPlus size={16} /><span class="grow">{t('addToList')}</span><ChevronRight size={14} />
  </button>
  <button role="menuitem" onclick={() => action('like')}>
    <Heart size={16} fill={item.liked ? 'currentColor' : 'none'} />{t(
      item.liked ? 'removeFavorite' : 'addFavorite',
    )}
  </button>
  {#if item.mid}<button role="menuitem" onclick={() => action('download')}>
      <Download size={16} /><span class="grow">{t('download')}</span><ChevronRight size={14} />
    </button>{/if}
  {#if !item.mid}
    <button role="menuitem" onclick={() => action('info')}><FileAudio size={16} />{t('audioInfo')}</button>
    <button role="menuitem" onclick={() => action('reveal')}>
      <FolderOpen size={16} />{t('revealFile')}
    </button>
  {/if}
  {#if inList || !item.mid}<hr />{/if}
  {#if inList}<button role="menuitem" onclick={() => action('remove')}>
      <ListMinus size={16} />{t('removeFromList')}
    </button>{/if}
  {#if !item.mid}<button role="menuitem" class="danger" onclick={() => action('forget')}>
      <Trash2 size={16} />{t('removeFromLibrary')}
    </button>{/if}
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 50;
    cursor: default;
    transform: none !important;
    border-radius: 0;
  }
  .actions-menu {
    position: fixed;
    width: 232px;
    z-index: 51;
    max-height: calc(100vh - 16px);
    overflow: auto;
    border-radius: 21px;
    background: var(--menu);
    padding: 7px;
    border: 1px solid var(--edge);
    box-shadow: var(--float);
    transform-origin: top left;
  }
  :global([data-glass='true']) .actions-menu {
    background: color-mix(in srgb, var(--menu) 85%, transparent);
    backdrop-filter: blur(var(--blur)) saturate(1.2);
  }
  header {
    display: flex;
    gap: 11px;
    align-items: center;
    margin: 6px 7px 7px;
    padding-bottom: 12px;
    border-bottom: 1px solid var(--line);
    font-size: 13px;
  }
  header small {
    font-size: 12px;
  }
  .actions-menu button {
    min-height: 36px;
    display: flex;
    font-size: 13px;
    border-radius: 11px;
    gap: 12px;
    justify-content: flex-start;
    text-align: left;
    padding: 0 12px;
    width: 100%;
  }
  .actions-menu button:hover:enabled,
  .actions-menu button:focus-visible {
    background: var(--tint);
    color: var(--accent-ink);
    outline-offset: -2px;
  }
  hr {
    border: 0;
    border-top: 1px solid var(--line);
    margin: 5px 8px;
  }
</style>
