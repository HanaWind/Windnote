<script lang="ts">
  import { scrollList } from './scroll';
  import { pace } from './playback-motion';
  import { prefersReducedMotion } from 'svelte/motion';
  import { Heart, Ellipsis, Play, Pause, X, Clock3, LoaderCircle, LocateFixed } from '@lucide/svelte';
  import {
    clock,
    visibleRange,
    outsideViewport,
    nearEnd,
    type Track,
    type More,
    type Membership,
  } from './models';
  import { still } from './motion';
  import { artistName, t } from './i18n.svelte';
  import Cover from './Cover.svelte';
  let {
    rows,
    current,
    playing,
    buffering,
    play,
    favorite,
    more,
    membership = 'unknown',
    remove,
    compact = false,
    hasMore = false,
    loading = false,
    load,
    autoLoad,
  }: {
    rows: Track[];
    current?: number;
    playing: boolean;
    buffering: boolean;
    play: (item: Track) => void;
    favorite: (item: Track) => void;
    more?: More;
    membership?: Membership;
    remove?: (index: number) => void;
    compact?: boolean;
    hasMore?: boolean;
    loading?: boolean;
    load?: () => void;
    autoLoad?: () => void;
  } = $props();
  let lastCount = 0;
  let addedFrom = $state(Infinity);
  $effect(() => {
    const count = rows.length;
    if (!compact && lastCount && count > lastCount && !still()) {
      addedFrom = lastCount;
      lastCount = count;
      const timer = window.setTimeout(() => (addedFrom = Infinity), 390);
      return () => {
        clearTimeout(timer);
        addedFrom = Infinity;
      };
    }
    lastCount = count;
  });
  let scroll = $state(0);
  let height = $state(0);
  let list: HTMLDivElement;
  let rowHeight = $derived(compact ? 57 : 60);
  const inset = 3;
  let range = $derived(visibleRange(rows.length, scroll - inset, height, rowHeight));
  let currentIndex = $derived(current === undefined ? -1 : rows.findIndex((item) => item.id === current));
  let showLocator = $derived(outsideViewport(currentIndex, scroll - inset, height, rowHeight));
  function equalizer(node: HTMLElement) {
    if (!playing || showLocator || prefersReducedMotion.current || still()) return;
    const bars = Array.from(node.children, (bar, i) =>
      bar.animate([{ transform: 'scaleY(.32)' }, { transform: 'scaleY(1)' }], {
        duration: 400,
        iterations: Infinity,
        easing: 'ease-in-out',
        direction: 'alternate',
        delay: [0, -300, -500][i],
      }),
    );
    const stop = pace(...bars);
    return () => {
      stop();
      for (const bar of bars) bar.cancel();
    };
  }
  export function show(id?: number, animate = false) {
    const i = id === current ? currentIndex : rows.findIndex((item) => item.id === id);
    if (i < 0) return;
    list.scrollTo({
      top: Math.max(0, inset + (i + 0.5) * rowHeight - list.clientHeight / 2),
      behavior: animate && !still() ? 'smooth' : 'instant',
    });
    scroll = list.scrollTop;
  }
  function keyNav(e: KeyboardEvent) {
    const focused = (e.target as HTMLElement).closest<HTMLElement>('[data-index]');
    if (focused && (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10'))) {
      e.preventDefault();
      more?.(rows[Number(focused.dataset.index)], e, rows);
      return;
    }
    if (!focused || !['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) return;
    e.preventDefault();
    const i = Number(focused.dataset.index);
    const index = Math.max(
      0,
      Math.min(
        rows.length - 1,
        e.key === 'Home' ? 0 : e.key === 'End' ? rows.length - 1 : i + (e.key === 'ArrowDown' ? 1 : -1),
      ),
    );
    list.scrollTop = Math.min(
      inset + index * rowHeight,
      Math.max(list.scrollTop, inset + (index + 1) * rowHeight - height),
    );
    scroll = list.scrollTop;
    requestAnimationFrame(() =>
      list
        .querySelector<HTMLButtonElement>('[data-index="' + index + '"] .song')
        ?.focus({ preventScroll: true }),
    );
  }
</script>

<div class={['tracks', { compact }]}>
  {#if !compact}
    <div class="grid labels">
      <span class="num" title={t('num')}>#</span><span>{t('songName')}</span>
      <span class="artist">{t('artist')}</span><span class="album">{t('albumName')}</span>
      <span></span><span class="duration" title={t('time')}><Clock3 size={15} /></span>
    </div>
  {/if}
  <div
    class="rows"
    {@attach (el) =>
      scrollList(el, () => {
        if (!autoLoad && hasMore && !loading) load?.();
      })}
    style:padding-top={inset + 'px'}
    bind:this={list}
    bind:clientHeight={height}
    onscroll={() => (scroll = list.scrollTop)}
  >
    <div
      role="list"
      aria-label={compact ? t('queue') : t('songName')}
      style:height={rows.length * rowHeight + 'px'}
      style:position="relative"
    >
      {#each rows.slice(range.start, range.end) as item, i (item.id)}
        {const index = $derived(i + range.start)}
        {const active = $derived(current === item.id)}
        {const label = $derived(
          t(active && (playing || buffering) ? 'pauseTrack' : 'playTrack', { name: item.title }),
        )}
        <div
          class={['row', 'grid', { active, appended: index >= addedFrom }]}
          data-index={index}
          oncontextmenu={(e) => {
            e.preventDefault();
            more?.(item, e, rows);
          }}
          style:height={rowHeight + 'px'}
          style:top={index * rowHeight + 'px'}
          role="listitem"
          aria-posinset={index + 1}
          aria-setsize={rows.length}
        >
          {#if !compact}<span class={['num', 'numbers', { top: index < 3 }]}>
              {#if active && buffering}<LoaderCircle class="loader" size={16} />
              {:else if active}<span class="bars" {@attach equalizer}><i></i><i></i><i></i></span>
              {:else}{String(index + 1).padStart(2, '0')}{/if}
            </span>{/if}
          <button
            class="song"
            aria-label={label + ' · ' + artistName(item.artist)}
            title={item.title + ' · ' + artistName(item.artist)}
            onclick={() => play(item)}
            onkeydown={keyNav}
          >
            <div class="thumb">
              <Cover track={item} size={compact ? 37 : 41} immediate={compact} />
              <span class="overlay">
                {#if active && (playing || buffering)}<Pause size={17} fill="currentColor" />{:else}<Play
                    size={17}
                    fill="currentColor"
                  />{/if}
              </span>
            </div>
            <span class="stack">
              <span class="track-title">
                <span class="ellipsis title">{item.title}</span>
                {#if item.vip}<span
                    class={['vip', { locked: membership === 'regular' }]}
                    title={t(
                      membership === 'regular'
                        ? 'vipRequired'
                        : membership === 'unknown'
                          ? 'vipHint'
                          : 'vipConfirmed',
                    )}
                  >
                    VIP
                  </span>{/if}
              </span>
              <small class="ellipsis by">{artistName(item.artist)}</small>
            </span>
          </button>
          {#if !compact}
            <span title={artistName(item.artist)} class="artist ellipsis">
              {artistName(item.artist)}
            </span>
            <span title={item.album} class="album ellipsis">{item.album || '—'}</span>
          {/if}
          <div class="buttons">
            <button
              class={['icon', { liked: item.liked }]}
              title={t(item.liked ? 'removeFavorite' : 'addFavorite')}
              aria-label={t(item.liked ? 'removeFavorite' : 'addFavorite')}
              aria-pressed={item.liked}
              onclick={() => favorite(item)}
            >
              <Heart size={17} fill={item.liked ? 'currentColor' : 'none'} />
            </button>
            {#if more}
              <button
                class="icon more"
                aria-label={t('more') + ' · ' + item.title}
                title={t('more')}
                onclick={(e) => more?.(item, e, rows)}
                aria-haspopup="menu"
              >
                <Ellipsis size={17} />
              </button>
            {/if}
          </div>
          {#if remove}
            <button
              class="icon"
              aria-label={t('removeQueue')}
              title={t('removeQueue')}
              onclick={() => remove?.(index)}
            >
              <X size={16} />
            </button>
          {:else}
            <span class="duration numbers">{item.duration ? clock(item.duration) : '–:––'}</span>
          {/if}
        </div>
      {/each}
    </div>
    {#if hasMore}
      {#key rows.length}
        <div class="bottom" {@attach (el) => autoLoad && nearEnd(el, autoLoad)}>
          <button class="pill" disabled={loading} onclick={() => load?.()}>
            {#if loading}<LoaderCircle class="loader" size={16} />{/if}{t('loadMore')}
          </button>
        </div>
      {/key}
    {/if}
  </div>
  {#if showLocator}
    <button
      class="locate"
      title={t('focusPlaying')}
      aria-label={t('focusPlaying')}
      onclick={() => show(current, true)}
    >
      <LocateFixed size={19} />
    </button>
  {/if}
</div>

<style>
  .track-title {
    display: flex;
    gap: 7px;
    align-items: center;
    max-width: 100%;
    min-width: 0;
  }
  .vip {
    font-size: 9px;
    font-weight: 690;
    letter-spacing: 0.02em;
    line-height: 1.3;
    padding: 1px 4px;
    border-radius: 5px;
    flex: none;
    color: var(--accent-ink);
    background: var(--tint);
    border: 1px solid var(--ring);
  }
  .vip.locked {
    color: var(--muted);
    background: var(--hover);
    border-color: var(--line);
  }
  .compact .buttons .more {
    display: none;
  }

  .tracks {
    position: relative;
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
    container-type: inline-size;
  }
  .grid {
    display: grid;
    align-items: center;
    grid-template-columns: 34px minmax(0, 1.52fr) minmax(0, 0.93fr) minmax(0, 1fr) 72px 50px;
    gap: clamp(9px, 1.8cqw, 24px);
    padding: 0 12px 0 5px;
    color: var(--muted);
    font-size: 13px;
  }
  .labels {
    flex-shrink: 0;
    height: 37px;
    font-size: 12px;
    color: var(--soft);
    border-bottom: 1px solid var(--line);
    margin-right: 9px;
  }
  .rows {
    overflow: auto hidden;
    overflow-y: auto;
    flex: 1;
    min-height: 0;
    overscroll-behavior: contain;
    scrollbar-gutter: stable;
  }
  .locate {
    position: absolute;
    bottom: 12px;
    right: 14px;
    width: 40px;
    height: 40px;
    border-radius: 50%;
    color: var(--accent-ink);
    background: var(--menu);
    border: 1px solid var(--ring);
    box-shadow: var(--raised);
    animation: appear 210ms var(--ease);
    z-index: 2;
  }
  .locate:hover {
    color: var(--on);
    background: var(--accent);
    transform: translateY(-2px);
  }
  .row {
    position: absolute;
    left: 0;
    right: 0;
    border-radius: 16px;
    transition: background-color var(--tap);
    contain: layout paint style;
  }
  .row.appended {
    animation: append 260ms var(--ease);
  }
  @keyframes append {
    from {
      opacity: 0;
      transform: translateY(9px);
    }
  }
  .row:hover,
  .row:focus-within {
    background: var(--hover);
  }
  .row.active {
    background: var(--tint);
  }
  .num,
  .duration {
    display: flex;
    align-items: center;
    justify-content: center;
    white-space: nowrap;
    color: var(--soft);
    font-size: 12px;
  }
  .top {
    color: var(--accent);
    font-weight: 600;
  }
  .duration {
    justify-content: flex-end;
  }
  .labels .duration {
    padding-right: 8px;
  }
  .song {
    height: 100%;
    gap: 13px;
    min-width: 0;
    justify-content: flex-start;
    color: var(--ink);
    text-align: left;
    position: static;
  }
  .song::after {
    content: '';
    position: absolute;
    inset: 0;
    border-radius: 16px;
  }
  .song:active:enabled {
    transform: none;
  }
  .song:focus-visible {
    outline: none;
  }
  .song:focus-visible::after {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .title {
    font-size: 14px;
    font-weight: 500;
  }
  .row.active .title {
    color: var(--accent-ink);
    font-weight: 600;
  }
  .thumb {
    position: relative;
    flex-shrink: 0;
    transition: transform var(--follow);
  }
  .by {
    display: none;
  }
  .overlay {
    display: grid;
    place-items: center;
    position: absolute;
    inset: 0;
    border-radius: 18%;
    opacity: 0;
    background: #1116;
    color: #fff;
    transition: opacity var(--tap);
  }
  .row:hover .overlay,
  .song:focus-visible .overlay {
    opacity: 1;
  }
  .song:active .thumb {
    transform: scale(0.92);
  }
  .buttons {
    display: flex;
    align-items: center;
    gap: 0;
  }
  .buttons,
  .row > .icon {
    position: relative;
    z-index: 1;
  }
  .buttons .more {
    opacity: 0.62;
  }
  .buttons .icon:not(.liked) {
    color: var(--soft);
  }
  .row:hover .more,
  .row:focus-within .more {
    opacity: 1;
  }
  .buttons .icon:hover {
    color: var(--ink);
  }
  .buttons .liked :global(svg) {
    animation: pop 320ms var(--ease);
  }
  .bottom {
    padding: 12px;
    text-align: center;
  }
  .bars {
    display: flex;
    align-items: center;
    justify-content: center;
    height: 18px;
    gap: 2px;
  }
  .bars i {
    background: var(--accent);
    width: 2.5px;
    height: 14px;
    border-radius: 4px;
  }
  .bars i:nth-child(2) {
    height: 19px;
  }
  .compact .grid {
    grid-template-columns: minmax(0, 1fr) 32px 32px;
    gap: 4px;
    padding: 0 7px;
  }
  .compact .by {
    display: block;
  }
  .compact .song {
    gap: 10px;
  }
  .compact .row > .icon {
    width: 32px;
  }
  .compact .title {
    font-size: 13px;
  }
  .compact .stack {
    gap: 2px;
  }
  @container (max-width:695px) {
    .grid {
      grid-template-columns: 30px minmax(0, 1.55fr) minmax(0, 1fr) 70px 40px;
      gap: 10px;
    }
    .artist {
      display: none;
    }
    .by {
      display: block;
    }
    .song {
      gap: 10px;
    }
  }
  @container (max-width:520px) {
    .grid {
      grid-template-columns: 24px minmax(0, 1fr) 70px 40px;
      gap: 8px;
    }
    .album {
      display: none;
    }
  }
</style>
