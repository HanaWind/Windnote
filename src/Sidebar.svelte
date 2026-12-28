<script lang="ts">
  import { scrollList } from './scroll';
  import { Compass, Heart, FolderClosed, Plus, ListMusic, Link2, ChevronRight, Music2 } from '@lucide/svelte';
  import { t } from './i18n.svelte';
  import {
    sidebarGroups,
    type Library,
    type LibrarySync,
    type Route,
    type Bookmark,
    type ListArt,
  } from './models';
  import { api, desktop } from './bridge';
  import Cover from './Cover.svelte';
  import ListCover from './ListCover.svelte';
  import Segments from './Segments.svelte';
  import logo from '../src-tauri/icons/windnote.svg';
  let {
    route,
    data,
    cloud,
    bookmarks,
    go,
    create,
    openLink,
    footer,
    collapsed,
    toggleSidebar,
  }: {
    route: Route;
    data: Library;
    cloud: LibrarySync;
    bookmarks: Bookmark[];
    go: (route: Route) => void;
    create: () => void;
    openLink: () => void;
    footer: import('svelte').Snippet;
    collapsed: boolean;
    toggleSidebar: () => void;
  } = $props();
  const links = [
    { id: 'home', icon: Compass },
    { id: 'likes', icon: Heart },
    { id: 'local', icon: FolderClosed },
  ] as const;
  let selected = $derived(links.findIndex((link) => link.id === route.view));
  let groups = $derived(sidebarGroups(cloud, bookmarks));
  const listTabs = ['createdTab', 'savedTab'] as const;
  type Section = (typeof listTabs)[number];
  let section = $state<Section>('createdTab');
  let shown = $derived(section === 'createdTab' ? groups.created : groups.saved);
  let selectedList = $derived.by(() => {
    if (route.view === 'playlist' && section === 'createdTab') {
      const id = route.id;
      return data.playlists.findIndex((list) => list.id === id);
    }
    if (route.view !== 'collection' || route.kind !== 'detail') return -1;
    const mid = route.mid;
    const index = shown.findIndex((item) => item.mid === mid);
    return index < 0 ? -1 : index + (section === 'createdTab' ? data.playlists.length : 0);
  });
  let listHost: HTMLElement;
  let listHeight = $state(0);
  let rememberedTop = 0;
  let restoreOffset = false;
  let toggleLabel = $derived(t(collapsed ? 'expandSidebar' : 'collapseSidebar'));
  function toggle() {
    // The same scroll container stays mounted in both modes. Removing the
    // tools makes it taller and can clamp the last few rows to a new maximum.
    if (!collapsed) rememberedTop = listHost.scrollTop;
    restoreOffset =
      collapsed &&
      rememberedTop > listHost.scrollTop &&
      listHost.scrollTop + listHost.clientHeight >= listHost.scrollHeight - 1;
    toggleSidebar();
  }
  $effect(() => {
    if (!collapsed && listHeight && restoreOffset) {
      listHost.scrollTop = rememberedTop;
      if (listHost.scrollTop >= rememberedTop) restoreOffset = false;
    }
  });
  let artwork = $state.raw<Record<string, ListArt>>({});
  let seen = new Set<string>();
  $effect(() => {
    // Follow direct playlist navigation (including back/forward), but do
    // not undo an explicit tab switch while the current song keeps playing.
    if (route.view === 'playlist') section = 'createdTab';
    if (route.view === 'collection' && route.kind === 'detail') {
      const mid = route.mid;
      if (groups.created.some((s) => s.mid === mid)) section = 'createdTab';
      else if (groups.saved.some((s) => s.mid === mid)) section = 'savedTab';
    }
  });
  // Sync and preview events replace the cloud object. Keep a warm cover
  // while the same account is active and discard it on logout.
  let signedIn = $derived(!!cloud.name);
  $effect(() => {
    if (signedIn) return;
    artwork = {};
    seen = new Set();
  });
  $effect(() => {
    void section;
    rememberedTop = 0;
    restoreOffset = false;
    listHost.scrollTop = 0;
  });
  // Read missing covers in small groups only after a list
  // approaches the viewport. Never let an old account update the new sidebar.
  $effect(() => {
    if (!desktop || !shown.length || !listHost) return;
    const visible = new Set<string>();
    let pending = false,
      disposed = false,
      timer: number | undefined;
    function request() {
      if (!disposed && !pending && visible.size && !timer) timer = window.setTimeout(flush, 160);
    }
    async function flush() {
      timer = undefined;
      if (disposed || pending || !visible.size) return;
      const ids = Array.from(visible).slice(0, 4);
      for (const id of ids) {
        visible.delete(id);
      }
      pending = true;
      try {
        const fresh = await api.sidebarArt(ids);
        if (!disposed) {
          for (const id of ids) {
            seen.add(id);
            visible.delete(id);
          }
          artwork = { ...artwork, ...fresh };
        }
      } catch {
        /* A private or unavailable list can still show its profile artwork. */
      } finally {
        pending = false;
        request();
      }
    }
    const observer = new IntersectionObserver(
      (changes) => {
        for (const change of changes) {
          const id = (change.target as HTMLElement).dataset.providerId;
          if (!id || seen.has(id)) continue;
          if (change.isIntersecting) visible.add(id);
          else visible.delete(id);
        }
        request();
      },
      { root: listHost, rootMargin: '60px 0px' },
    );
    for (const el of listHost.querySelectorAll('[data-provider-id]')) observer.observe(el);
    return () => {
      disposed = true;
      observer.disconnect();
      window.clearTimeout(timer);
    };
  });
  let index = $derived.by(() => {
    const local = new Map<number, Library['tracks'][number]>();
    for (const item of data.tracks) local.set(item.id, item);
    return local;
  });
</script>

<aside class={{ collapsed }}>
  <div data-tauri-drag-region class="brand-row">
    <button
      class="brand"
      data-no-bloom
      title={toggleLabel}
      aria-label={'Windnote · ' + toggleLabel}
      aria-expanded={!collapsed}
      onclick={toggle}
    >
      <img src={logo} alt="" draggable="false" /><b>Windnote</b>
    </button>
  </div>
  <nav aria-label={t('library')}>
    {#if selected >= 0}<i class="indicator" style:--index={selected}></i>{/if}
    {#each links as { id, icon: Icon }}
      <button
        class={['nav-link', { selected: route.view === id }]}
        title={t(id)}
        aria-label={t(id)}
        aria-current={route.view === id ? 'page' : undefined}
        onclick={() => go(id === 'home' ? { view: 'home', chart: '26' } : { view: id })}
      >
        <span class="disc"><Icon size={18} /></span><span class="label ellipsis">{t(id)}</span>
        {#if route.view === id}<ChevronRight class="arrow" size={14} />{/if}
      </button>
    {/each}
  </nav>
  <div class="separator"></div>
  <div class="tools" inert={collapsed}>
    <div class="tools-content">
      <div class="list-head flex">
        <span class="label grow">{t('playlists')}</span>
        <button class="icon" title={t('openList')} aria-label={t('openList')} onclick={openLink}>
          <Link2 size={15} />
        </button>
        <button class="icon" title={t('addPlaylist')} aria-label={t('addPlaylist')} onclick={create}>
          <Plus size={17} />
        </button>
      </div>
      <div class="list-tabs">
        <Segments
          label={t('playlists')}
          options={listTabs}
          value={section}
          onchange={(next) => (section = next)}
        />
      </div>
    </div>
  </div>
  <div class="my-lists" {@attach scrollList} bind:this={listHost} bind:clientHeight={listHeight}>
    {#if selectedList >= 0}<i class="indicator" style:--index={selectedList}></i>{/if}
    {#if section === 'createdTab'}
      {#each data.playlists as list (list.id)}
        {const first = $derived(index.get(list.tracks[0]))}
        <button
          class={['playlist', { selected: route.view === 'playlist' && route.id === list.id }]}
          title={list.name}
          aria-label={list.name}
          aria-current={route.view === 'playlist' && route.id === list.id ? 'page' : undefined}
          onclick={() => go({ view: 'playlist', id: list.id })}
        >
          {#if first}<Cover track={first} size={32} />{:else}<span class="stub">
              <ListMusic size={17} />
            </span>{/if}
          <span class="label ellipsis">{list.name}</span>
        </button>
      {/each}
    {/if}
    {#snippet linksFor(items: typeof groups.created)}
      {#each items as item (item.mid)}
        {const meta = $derived({
          cover: item.art?.cover || artwork[item.mid]?.cover || '',
          description: item.art?.description || artwork[item.mid]?.description || '',
        })}
        {const active = $derived(
          route.view === 'collection' && route.kind === 'detail' && route.mid === item.mid,
        )}
        <button
          class={['playlist', { selected: active }]}
          data-provider-id={item.art?.cover ? undefined : item.mid}
          title={item.title}
          aria-label={item.title}
          aria-current={active ? 'page' : undefined}
          onclick={() =>
            go({ view: 'collection', kind: 'detail', mid: item.mid, title: item.title, art: meta })}
        >
          <ListCover url={meta.cover} fallback={artwork[item.mid]?.cover} name={item.title} size={33} />
          <span class="label ellipsis">{item.title}</span>
        </button>
      {/each}
    {/snippet}
    {@render linksFor(shown)}
    {#if !collapsed && section === 'createdTab' && !data.playlists.length && !shown.length}
      <button class="playlist new" onclick={create}>
        <span class="stub"><Music2 size={16} /></span><span class="label">{t('addPlaylist')}</span>
      </button>
    {/if}
    {#if !collapsed && section === 'savedTab' && !shown.length}
      <small>{t('noPlaylists')}</small>
    {/if}
  </div>
  {@render footer()}
</aside>

<style>
  aside {
    width: 100%;
    display: flex;
    flex-direction: column;
    min-height: 0;
    min-width: 0;
    padding: 0 12px;
    --height: 52px;
    --fold: 320ms var(--ease);
    transition: padding var(--fold);
  }
  .brand-row {
    height: 76px;
    display: flex;
    align-items: center;
    margin-bottom: 6px;
    flex-shrink: 0;
  }
  .brand {
    max-width: 100%;
    height: 52px;
    justify-content: flex-start;
    gap: 9px;
    padding-inline: 6px;
    transition:
      padding var(--fold),
      background-color var(--tap);
  }
  .brand:enabled:active {
    transform: none;
    background: var(--hover);
  }
  .brand > * {
    pointer-events: none;
  }
  .brand img {
    width: 36px;
    height: 40px;
    flex: none;
    object-fit: contain;
    display: block;
  }
  :global([data-dark='true']) .brand img {
    filter: brightness(0) invert(1);
  }
  .brand b {
    font-size: 22px;
    letter-spacing: -0.055em;
    font-weight: 690;
  }
  .brand b,
  .nav-link .label,
  .playlist .label,
  .nav-link :global(.arrow) {
    transition:
      opacity 160ms var(--ease) 85ms,
      transform var(--fold),
      visibility 0s 85ms;
  }
  .collapsed .brand b,
  .collapsed .nav-link .label,
  .collapsed .playlist .label,
  .collapsed .nav-link :global(.arrow) {
    opacity: 0;
    transform: translateX(-7px);
    visibility: hidden;
    transition-delay: 0s, 0s, 120ms;
  }
  nav,
  .my-lists {
    position: relative;
    display: grid;
    gap: 4px;
    align-content: start;
    grid-template-columns: minmax(0, 1fr);
    min-width: 0;
  }
  .indicator {
    position: absolute;
    inset: 0 0 auto;
    height: var(--height);
    background: var(--selected);
    border-radius: 18px;
    transition: transform var(--follow);
    transform: translateY(calc(var(--index) * (var(--height) + 4px)));
  }
  .nav-link,
  .playlist {
    height: var(--height);
    min-width: 0;
    padding: 0 11px 0 9px;
    gap: 12px;
    justify-content: flex-start;
    border-radius: 18px;
    font-size: 14px;
    font-weight: 495;
    text-align: left;
  }
  .nav-link:not(.selected):hover,
  .playlist:not(.selected):hover {
    background: var(--hover);
  }
  .selected {
    font-weight: 660;
  }
  .disc,
  .stub {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 34px;
    height: 34px;
    line-height: 0;
    flex: none;
    border-radius: 50%;
    transition:
      color var(--tap),
      background var(--tap),
      transform var(--follow);
  }
  .disc :global(svg) {
    display: block;
    position: static;
    margin: 0;
    flex-shrink: 0;
    transform: none;
  }
  .selected .disc {
    background: var(--accent);
    color: var(--on);
    box-shadow: var(--selection-glow);
    animation: pop 0.34s var(--ease);
  }
  .nav-link:hover .disc {
    transform: scale(1.065);
  }
  .nav-link :global(.arrow) {
    margin-left: auto;
    color: var(--muted);
    animation: appear 0.25s;
  }
  .separator {
    height: 1px;
    margin: 18px 10px 11px;
    background: var(--line);
    flex-shrink: 0;
  }
  .tools {
    display: grid;
    grid-template-rows: 1fr;
    flex: none;
    transition:
      grid-template-rows var(--fold),
      opacity 150ms var(--ease) 80ms;
  }
  .tools-content {
    min-height: 0;
    overflow: hidden;
    white-space: nowrap;
  }
  .collapsed .tools {
    grid-template-rows: 0fr;
    opacity: 0;
    transition-delay: 0s;
  }
  .list-head {
    padding: 0 3px 0 13px;
    font-size: 12px;
    color: var(--muted);
    font-weight: 620;
    margin-bottom: 5px;
    gap: 1px;
  }
  .list-head .icon {
    width: 28px;
    height: 30px;
  }
  .my-lists {
    overflow: hidden auto;
    overscroll-behavior: contain;
    min-height: 0;
    flex: 1;
    gap: 2px;
  }
  .list-tabs {
    margin: 0 4px 7px;
  }
  .list-tabs :global(.segments) {
    min-height: 32px;
  }
  .list-tabs :global(button) {
    height: 26px;
    font-size: 12px;
    padding: 0 4px;
  }
  .my-lists > small {
    text-align: center;
    margin: 14px auto;
  }
  .playlist {
    font-size: 13px;
    height: 48px;
    gap: 10px;
    border-radius: 14px;
    content-visibility: auto;
    contain-intrinsic-size: auto 48px;
  }
  .playlist .label {
    flex: 1;
    min-width: 0;
    align-items: stretch;
  }
  .my-lists .indicator {
    pointer-events: none;
    height: 48px;
    border-radius: 14px;
    transform: translateY(calc(var(--index) * 50px));
  }
  .stub {
    border-radius: 9px;
    background: var(--tile);
    color: var(--accent-ink);
  }
  .new {
    color: var(--muted);
  }
  .new .stub {
    background: transparent;
    border: 1px dashed var(--ring);
  }
  aside.collapsed {
    padding-inline: 12px;
  }
  .collapsed .brand {
    padding-inline: 8px;
  }
  .collapsed .my-lists {
    scrollbar-width: none;
  }
  .collapsed .my-lists::-webkit-scrollbar {
    display: none;
  }
  .collapsed .playlist {
    padding-inline: 9.5px;
  }
  @media (max-width: 1050px) {
    aside {
      padding: 0 10px;
    }
    .brand b {
      font-size: 20px;
    }
    .brand {
      gap: 5px;
      padding-inline: 3px;
    }
    .list-head {
      padding-inline: 7px 0;
      font-size: 11px;
    }
    .playlist {
      gap: 7px;
      padding-inline: 6px;
      font-size: 12px;
    }
  }
  @media (max-width: 930px) {
    aside {
      padding-inline: 8px;
    }
  }
  @media (max-height: 655px) {
    aside {
      --height: 44px;
    }
    .brand-row {
      height: 61px;
    }
    .separator {
      margin-block: 9px 5px;
    }
  }
</style>
