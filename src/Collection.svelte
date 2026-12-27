<script lang="ts">
  import { untrack } from 'svelte';
  import {
    Pin,
    PinOff,
    FolderPlus,
    SearchX,
    Heart,
    CloudOff,
    ScanQrCode,
    Play,
    RefreshCw,
    LoaderCircle,
    Trash2,
    Music2,
    UserRound,
    ChevronRight,
    ListMusic,
    SlidersHorizontal,
    LocateFixed,
  } from '@lucide/svelte';
  import { api } from './bridge';
  import { prefs, t, errorText, type Key } from './i18n.svelte';
  import { reveal } from './motion';
  import {
    catalogRequest,
    asTrack,
    mergedLikes,
    appendPage,
    libraryView,
    durationText,
    type Playback,
    type Route,
    type Library,
    type LibrarySync,
    type Page,
    type Song,
    type Track,
    type SearchKind,
  } from './models';
  import Charts from './Charts.svelte';
  import Segments from './Segments.svelte';
  import Tracks from './Tracks.svelte';
  import Cover from './Cover.svelte';
  import Modal from './Modal.svelte';
  import DurationFilter from './DurationFilter.svelte';
  import type { Bookmark, More } from './models';
  import ListCover from './ListCover.svelte';
  let {
    route,
    data,
    cloud,
    account,
    expired,
    p,
    scanning,
    syncing,
    go,
    play,
    favorite,
    more,
    login,
    addFolder,
    sync,
    removeList,
    current,
    bookmarks,
    pinList,
  }: {
    expired: () => void;
    bookmarks: Bookmark[];
    pinList: (id: string, name: string) => void;
    route: Route;
    data: Library;
    cloud: LibrarySync;
    account: string;
    p: Playback;
    scanning: boolean;
    syncing: boolean;
    go: (route: Route) => void;
    play: (track: Track, rows: Track[], force?: boolean) => void;
    favorite: (track: Track) => void;
    more: More;
    login: () => void;
    addFolder: () => void;
    sync: () => void;
    removeList: () => void;
    current?: Track;
  } = $props();
  let remote = $state.raw<Page>({ items: [], name: '', hasMore: false, limited: false });
  let page = $state(0),
    loading = $state(false),
    issue = $state(''),
    instance = 0;
  let list = $state<Tracks>();
  let dialog = $state<'filter' | null>(null);
  let listKey = $derived(route.view === 'collection' && route.kind === 'detail' ? route.mid : '');
  let pinned = $derived(bookmarks.some((item) => item.id === listKey));
  let req = $derived(catalogRequest(route));
  let connected = $derived(!!account);
  let libraryId = $derived(route.view === 'playlist' ? route.id : null);
  let playlist = $derived(data.playlists.find((list) => list.id === libraryId));
  let cloudIds = $derived(new Set(cloud.favorites.map((item) => item.mid)));
  let likes = $derived(mergedLikes(data, cloud.favorites));
  let likedIds = $derived(new Set(likes.map((item) => item.mid).filter(Boolean)));
  let rows = $derived.by(() => {
    if (route.view === 'likes') return likes;
    if (req) return remote.items.map((item) => asTrack(item, likedIds.has(item.mid)));
    return libraryView(data, route.view, libraryId, route.view === 'search' ? route.q : '').map((item) =>
      item.mid && cloudIds.has(item.mid) ? { ...item, liked: true } : item,
    );
  });
  let portrait = $derived(route.view === 'search' && route.tab !== 'song' && route.tab !== 'local');
  let duration = $derived(rows.reduce((s, item) => s + item.duration, 0));
  let title = $derived.by(() => {
    switch (route.view) {
      case 'home':
        return t(('chart' + route.chart) as Key);
      case 'collection':
        return route.title || remote.name || t('playlist');
      case 'playlist':
        return playlist?.name ?? t('playlist');
      case 'search':
        return t('searchFor', { query: route.q });
      default:
        return t(route.view);
    }
  });
  let localFilter = $derived(prefs.minSeconds ? t('atLeast', { n: prefs.minSeconds }) : t('filterOff'));
  let visible = $derived(!!current && rows.some((row) => row.id === current?.id));
  const searchTabs: SearchKind[] = ['song', 'album', 'singer', 'playlist', 'local'];
  $effect(() => {
    const target = req;
    const signed = connected;
    untrack(() => {
      if (target) void load(false, signed);
      else {
        ++instance;
        issue = '';
        loading = false;
        page = 0;
      }
    });
    return () => {
      instance++;
    };
  });
  async function load(append = false, signed = !!account) {
    const request = req;
    if (!request) return;
    const token = ++instance;
    issue = '';
    if (!append) {
      page = 0;
      remote = { items: [], name: '', hasMore: false, limited: false };
    }
    if (!signed && request.kind === 'playlist') {
      issue = 'qqSignIn';
      loading = false;
      return;
    }
    loading = true;
    const next = page + 1;
    try {
      const result = await api.query(request.kind, request.keyword, next);
      if (token !== instance) return;
      if (append) {
        const merged = appendPage(remote.items, result.items);
        result.hasMore = result.hasMore && merged.length > remote.items.length;
        result.items = merged;
      }
      page = next;
      remote = result;
    } catch (e) {
      if (token === instance) {
        issue = String(e);
        if (signed && issue === 'qqSignIn') expired();
      }
    } finally {
      if (token === instance) loading = false;
    }
  }
  function openCollection(item: Song, kind: 'detail' | 'albumSongs' | 'singerSongs' = 'detail') {
    go({ view: 'collection', mid: item.mid, title: item.title, art: item.art, kind });
  }
  function searchTab(tab: SearchKind) {
    if (route.view === 'search' && route.tab !== tab) go({ ...route, tab });
  }
  let artwork = $derived(
    route.view === 'collection'
      ? {
          cover: remote.art?.cover || route.art?.cover,
          description: remote.art?.description || route.art?.description,
        }
      : undefined,
  );
</script>

{#if dialog === 'filter'}
  <Modal title={t('filter')} close={() => (dialog = null)}>
    <DurationFilter expanded />
    <div class="bottom-actions">
      <button class="pill" onclick={() => (dialog = null)}>{t('ok')}</button>
      <button
        class="pill main"
        onclick={() => {
          dialog = null;
          addFolder();
        }}
      >
        <FolderPlus size={16} />{t('scanNow')}
      </button>
    </div>
  </Modal>
{/if}
{#snippet signIn()}
  <button class="pill main" onclick={login}><ScanQrCode size={16} />{t('login')}</button>
{/snippet}
{#snippet folder()}
  <button class="pill main" onclick={addFolder} disabled={scanning}>
    <FolderPlus size={16} />{t('addFolder')}
  </button>
{/snippet}
{#snippet collectionCard(item: Song, kind: 'detail' | 'albumSongs' | 'singerSongs' = 'detail')}
  <button class="collection-card" onclick={() => openCollection(item, kind)}>
    {#if item.art?.cover}<ListCover
        name={item.title}
        url={item.art.cover}
        size={48}
      />{:else if item.albumMid}
      <Cover track={asTrack(item, false)} size={48} />
    {:else}
      <span class="symbol">
        {#if kind === 'singerSongs'}<UserRound size={20} />{:else}<ListMusic size={21} />{/if}
      </span>
    {/if}
    <span class="stack grow">
      <strong class="ellipsis" title={item.title}>{item.title}</strong>
      {#if item.artist && item.artist !== item.title}<small class="ellipsis">{item.artist}</small>{/if}
    </span>
    <ChevronRight size={16} />
  </button>
{/snippet}
{#snippet playAll()}
  <button
    class="pill main play-all"
    onclick={() => play(rows[0], rows, true)}
    disabled={!rows.length || portrait}
  >
    <Play size={15} fill="currentColor" />{t('playAll')}
  </button>
{/snippet}
{#if route.view === 'home'}
  <header class="flex home-head">
    <h1 class="grow">{t('home')}</h1>
  </header>
  <Charts current={route.chart} select={(chart) => go({ view: 'home', chart })} />
{/if}
<header class={['flex', { home: route.view === 'home' }]}>
  {#if listKey}<ListCover url={artwork?.cover} name={title} size={74} />{/if}
  <div class={['grow', 'heading', { inline: route.view === 'home' }]}>
    {#if route.view === 'home'}<h2 class="ellipsis">{title}</h2>
      {#if remote.name}<small>{t('updated', { date: remote.name.replaceAll('-', '.') })}</small>{/if}
    {:else}
      <h1 class="ellipsis" {title}>{title}</h1>
      {#if artwork?.description}<p class="description" title={artwork.description}>
          {artwork.description}
        </p>{/if}
      {#if route.view !== 'search' && rows.length}
        <small>
          {t('count', { count: rows.length })}{duration
            ? '  ·  ' + durationText(duration, prefs.language)
            : ''}
        </small>
      {/if}
    {/if}
  </div>
  <div class="flex actions">
    {#if route.view === 'local'}
      <button
        class="pill filter"
        title={t('filter')}
        aria-label={t('filter') + ' · ' + localFilter}
        onclick={() => (dialog = 'filter')}
      >
        <SlidersHorizontal size={15} />{localFilter}
      </button>
      {#if rows.length}{@render folder()}{/if}
    {:else if listKey}
      <button
        class="icon"
        disabled={!pinned && (!page || loading)}
        aria-label={t(pinned ? 'unpinList' : 'saveList')}
        title={t(pinned ? 'unpinList' : 'saveList')}
        onclick={() => pinList(listKey, title)}
      >
        {#if pinned}<PinOff size={17} />{:else}<Pin size={17} />{/if}
      </button>
    {:else if route.view === 'playlist'}
      <button class="icon" title={t('deleteList')} aria-label={t('deleteList')} onclick={removeList}>
        <Trash2 size={17} />
      </button>
    {:else if route.view === 'likes' && account}
      <button class="pill" disabled={syncing} onclick={sync}>
        <RefreshCw size={15} class={syncing ? 'loader' : ''} />{t('sync')}
      </button>
    {/if}
    {#if visible && current && !portrait}
      <button
        class="icon"
        title={t('focusPlaying')}
        aria-label={t('focusPlaying')}
        onclick={() => list?.show(current?.id)}
      >
        <LocateFixed size={17} />
      </button>
    {/if}
    {#if req && route.view !== 'search'}<button
        class="icon"
        title={t('refresh')}
        aria-label={t('refresh')}
        disabled={loading}
        onclick={() => load()}
      >
        <RefreshCw size={16} class={loading ? 'loader' : ''} />
      </button>{/if}
    {#if !portrait && (rows.length || route.view === 'home')}{@render playAll()}{/if}
  </div>
</header>
{#if route.view === 'search'}
  <div class="filters">
    <Segments label={t('search')} value={route.tab} options={searchTabs} onchange={searchTab} />
  </div>
{/if}
{#if issue && page === 0}
  <div class="empty" in:reveal>
    <span class="illus"><CloudOff /></span><strong>{errorText(issue)}</strong>
    {#if issue === 'qqSignIn'}{@render signIn()}{:else}<button class="pill" onclick={() => load()}>
        <RefreshCw size={15} />{t('tryAgain')}
      </button>{/if}
  </div>
{:else if loading && page === 0}
  <div class="skeleton" role="status" aria-label={t('loading')}>
    {#each [1, 2, 3, 4, 5, 6, 7] as n}<div style:--n={n}><i></i><i></i><i></i><i></i></div>{/each}
  </div>
{:else if !rows.length}
  <div class="empty" in:reveal>
    {#if route.view === 'local'}
      <span class="illus"><FolderPlus /></span>
      <h2>{t('emptyLocal')}</h2>
      <span>{t('emptyLocalNote')}</span>{@render folder()}
    {:else if route.view === 'likes'}
      {#if syncing}
        <LoaderCircle class="loader" /><span>{t('syncing')}</span>
      {:else}
        <span class="illus"><Heart /></span>
        <h2>{t('emptyLikes')}</h2>
        <span>{t('emptyLikesNote')}</span>
        {#if !account}{@render signIn()}{:else}<button
            class="pill"
            onclick={() => go({ view: 'home', chart: '26' })}
          >
            {t('home')}
          </button>{/if}
      {/if}
    {:else if route.view === 'playlist'}
      <span class="illus"><Music2 /></span>
      <h2>{t('emptyList')}</h2>
      <span>{t('emptyListNote')}</span>
      <button class="pill" onclick={() => go({ view: 'local' })}>{t('local')}</button>
    {:else}
      <span class="illus"><SearchX /></span>
      <h2>{t('noResults')}</h2>
      {#if route.view === 'search'}<span>{t('searchAgain')}</span>{/if}
    {/if}
  </div>
{:else if portrait}
  <div class="results" in:reveal>
    <div class="collections">
      {#each remote.items as item (item.mid)}
        {@render collectionCard(
          item,
          route.view === 'search' && route.tab === 'singer'
            ? 'singerSongs'
            : route.view === 'search' && route.tab === 'album'
              ? 'albumSongs'
              : 'detail',
        )}
      {/each}
    </div>
    {#if remote.hasMore}<button class="pill load" disabled={loading} onclick={() => load(true)}>
        {t('loadMore')}
      </button>{/if}
  </div>
{:else}
  {#key route}
    <div class="tracks-wrapper" in:reveal={{ dy: 8, duration: 320, scale: 1 }}>
      <Tracks
        bind:this={list}
        {rows}
        current={current?.id}
        playing={p.playing}
        buffering={p.buffering}
        play={(item) => play(item, rows)}
        {favorite}
        {more}
        membership={cloud.membership}
        hasMore={!!req && remote.hasMore}
        {loading}
        load={() => load(true)}
      />
    </div>
  {/key}
{/if}
{#if issue && page > 0}<small class="danger">{errorText(issue)}</small>{/if}

<style>
  .description {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    margin: 3px 0;
    color: var(--muted);
    font-size: 12.5px;
    line-height: 1.55;
    overflow: hidden;
    user-select: text;
  }

  .bottom-actions {
    display: flex;
    justify-content: flex-end;
    gap: 9px;
    margin-top: 20px;
  }

  header {
    margin-bottom: 16px;
    min-height: 40px;
    flex-shrink: 0;
  }
  .home-head {
    margin-bottom: 12px;
    min-height: 32px;
  }
  .home {
    margin-bottom: 4px;
    min-height: 36px;
  }
  .heading {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .inline {
    flex-direction: row;
    align-items: baseline;
    gap: 12px;
  }
  .heading small {
    color: var(--soft);
    white-space: nowrap;
  }
  .actions {
    gap: 7px;
    color: var(--muted);
  }
  .play-all {
    min-height: 35px;
    gap: 7px;
    padding: 0 16px;
  }
  .filters {
    max-width: 480px;
    width: 100%;
    margin-bottom: 14px;
  }
  .tracks-wrapper {
    display: flex;
    flex-direction: column;
    min-height: 0;
    flex: 1;
    transform-origin: top center;
  }
  .empty {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    padding-bottom: 4%;
    color: var(--muted);
    text-align: center;
    font-size: 13px;
    overflow: auto;
  }
  .empty h2,
  .empty strong {
    color: var(--ink);
  }
  .empty button {
    margin-top: 10px;
  }
  .illus {
    height: 85px;
    width: 85px;
    border-radius: 30px;
    margin-bottom: 9px;
    background: linear-gradient(145deg, var(--selected), var(--tile));
    display: grid;
    place-items: center;
    color: var(--accent);
    box-shadow:
      inset 0 0 0 1px var(--edge),
      0 10px 25px var(--shade);
  }
  .illus :global(svg) {
    width: 34px;
    height: 34px;
    stroke-width: 1.45;
  }
  .results {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 3px 5px;
  }
  .results .load {
    margin: 12px auto;
    display: flex;
  }
  .collections {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(262px, 100%), 1fr));
    gap: 12px;
    margin-bottom: 23px;
  }
  .collection-card {
    padding: 13px;
    gap: 13px;
    box-shadow: 0 0 0 1px var(--line);
    background: var(--tile);
    border-radius: 19px;
  }
  .collection-card:hover {
    background: var(--hover);
  }
  .symbol {
    width: 46px;
    height: 46px;
    border-radius: 16px;
    display: grid;
    place-items: center;
    color: var(--accent);
    background: var(--selected);
  }
  .skeleton {
    flex: 1;
    overflow: hidden;
    animation: appear 0.16s;
    padding-top: 26px;
  }
  .skeleton div {
    display: grid;
    grid-template-columns: 42px 1fr 0.8fr 0.7fr;
    gap: 16px;
    align-items: center;
    height: 60px;
    padding: 0 34px;
    animation: pulse 1.2s calc(var(--n) * 0.06s) infinite alternate;
  }
  .skeleton i {
    display: block;
    width: 65%;
    height: 12px;
    background: var(--hover);
    border-radius: 10px;
  }
  .skeleton i:first-child {
    height: 42px;
    width: 42px;
  }
  @keyframes pulse {
    from {
      opacity: 0.45;
    }
    to {
      opacity: 1;
    }
  }
  @media (max-height: 655px) {
    .home-head {
      margin-bottom: 7px;
      min-height: 29px;
    }
    header {
      margin-bottom: 10px;
    }
    .home {
      margin-bottom: 0;
    }
    .empty {
      padding-bottom: 0;
    }
    .illus {
      height: 62px;
      width: 62px;
      border-radius: 21px;
    }
  }
  @media (max-width: 900px) {
    .actions {
      gap: 3px;
    }
    .filter {
      padding-inline: 12px;
    }
  }
</style>
