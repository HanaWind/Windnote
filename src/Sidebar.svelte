<script lang="ts">
  import {
    Compass,
    Heart,
    FolderClosed,
    Plus,
    ListMusic,
    Link2,
    ChevronRight,
    Music2,
  } from '@lucide/svelte';
  import { t } from './i18n.svelte';
  import {
    sidebarLists,
    type Library,
    type LibrarySync,
    type Route,
    type Bookmark,
    type ListArt,
  } from './models';
  import { api, desktop } from './bridge';
  import Cover from './Cover.svelte';
  import ListCover from './ListCover.svelte';
  import logo from '../src-tauri/icons/windnote.svg';
  let {
    route,
    data,
    cloud,
    bookmarks,
    go,
    create,
    openLink,
  }: {
    route: Route;
    data: Library;
    cloud: LibrarySync;
    bookmarks: Bookmark[];
    go: (route: Route) => void;
    create: () => void;
    openLink: () => void;
  } = $props();
  const links = [
    { id: 'home', icon: Compass },
    { id: 'likes', icon: Heart },
    { id: 'local', icon: FolderClosed },
  ] as const;
  let selected = $derived(links.findIndex((link) => link.id === route.view));
  let lists = $derived(sidebarLists(cloud, bookmarks));
  let listHost: HTMLElement;
  let artwork = $state.raw<Record<string, ListArt>>({});
  // Read descriptions and missing covers in small groups only after a list
  // approaches the viewport. Never let an old account update the new sidebar.
  $effect(() => {
    const entries = lists;
    artwork = {};
    if (!desktop || !entries.length || !listHost) return;
    const visible = new Set<string>();
    const seen = new Set<string>();
    let pending = false,
      disposed = false,
      timer: number | undefined;
    function request() {
      if (!disposed && !pending && visible.size && !timer) timer = window.setTimeout(flush, 160);
    }
    async function flush() {
      timer = undefined;
      if (disposed || pending || !visible.size) return;
      const ids = Array.from(visible).slice(0, 8);
      for (const id of ids) {
        visible.delete(id);
        seen.add(id);
      }
      pending = true;
      try {
        const fresh = await api.sidebarArt(ids);
        if (!disposed) artwork = { ...artwork, ...fresh };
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
  let index = $derived(new Map(data.tracks.map((track) => [track.id, track])));
</script>

<aside>
  <div data-tauri-drag-region class="brand"><img src={logo} alt="" draggable="false" /><b>Windnote</b></div>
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
  <div class="list-head flex">
    <span class="label grow">{t('playlists')}</span>
    <button class="icon" title={t('openList')} aria-label={t('openList')} onclick={openLink}>
      <Link2 size={15} />
    </button>
    <button class="icon" title={t('addPlaylist')} aria-label={t('addPlaylist')} onclick={create}>
      <Plus size={17} />
    </button>
  </div>
  <div class="my-lists" bind:this={listHost}>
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
    {#each lists as item (item.mid)}
      {const meta = $derived({
        cover: item.art?.cover || artwork[item.mid]?.cover || '',
        description: item.art?.description || artwork[item.mid]?.description || '',
      })}
      {const active = $derived(
        route.view === 'collection' && route.kind === 'detail' && route.mid === item.mid,
      )}
      <button
        class={['playlist', { selected: active }]}
        data-provider-id={item.art?.cover && item.art.description ? undefined : item.mid}
        title={item.title + (meta.description ? ' · ' + meta.description : '')}
        aria-label={item.title}
        aria-current={active ? 'page' : undefined}
        onclick={() =>
          go({ view: 'collection', kind: 'detail', mid: item.mid, title: item.title, art: meta })}
      >
        <ListCover url={meta.cover} fallback={artwork[item.mid]?.cover} name={item.title} size={33} />
        <span class="label stack">
          <span class="ellipsis">{item.title}</span>{#if meta.description}<small class="ellipsis">
              {meta.description}
            </small>{/if}
        </span>
      </button>
    {/each}
    {#if !data.playlists.length && !lists.length}
      <button class="playlist new" onclick={create}>
        <span class="stub"><Music2 size={16} /></span><span class="label">{t('addPlaylist')}</span>
      </button>
    {/if}
  </div>
</aside>

<style>
  aside {
    display: flex;
    flex-direction: column;
    min-height: 0;
    min-width: 0;
    padding: 0 13px 6px 15px;
    --height: 52px;
  }
  .brand {
    height: 76px;
    display: flex;
    align-items: center;
    gap: 9px;
    padding-left: 6px;
    margin-bottom: 6px;
    flex-shrink: 0;
  }
  .brand > * {
    pointer-events: none;
  }
  .brand img {
    width: 36px;
    height: 40px;
    object-fit: contain;
    transition: transform var(--follow);
  }
  .brand:hover img {
    transform: rotate(8deg) scale(1.06);
  }
  :global([data-dark='true']) .brand img {
    filter: brightness(0) invert(1);
  }
  .brand b {
    font-size: 22px;
    letter-spacing: -0.055em;
    font-weight: 690;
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
  .playlist:hover {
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
    overflow: auto;
    min-height: 0;
    flex: 1;
    gap: 2px;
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
  .playlist small {
    font-size: 11px;
  }
  .playlist.selected {
    background: var(--selected);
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
  @media (max-width: 930px) {
    aside {
      padding: 0 10px 7px;
    }
    .brand b,
    .label,
    .nav-link :global(.arrow),
    .new {
      display: none;
    }
    .brand,
    .list-head,
    .nav-link,
    .playlist {
      justify-content: center;
      padding: 0;
    }
    .list-head {
      gap: 0;
    }
  }
  @media (max-height: 655px) {
    aside {
      --height: 44px;
    }
    .brand {
      height: 61px;
    }
    .separator {
      margin-block: 9px 5px;
    }
  }
</style>
