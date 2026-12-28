<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { scrollbars, scrollList } from './scroll';
  import { listen, type UnlistenFn } from '@tauri-apps/api/event';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import {
    ChevronLeft,
    ChevronRight,
    Search,
    Settings as Gear,
    Download,
    PanelsTopLeft,
    Minus,
    Square,
    X,
    LoaderCircle,
    FolderPlus,
    Plus,
    ListMusic,
    Trash2,
    ListMinus,
    Check,
    CircleAlert,
    Heart,
  } from '@lucide/svelte';
  import { api, desktop, type QQProfile } from './bridge';
  import { trackActivity } from './activity';
  import { setMini } from './mini';
  import { t, prefs, errorText, artistName } from './i18n.svelte';
  import {
    type Track,
    type Library,
    type Action,
    type Playback,
    type LibrarySync,
    type Report,
    type Route,
    type Preferences,
    canTransport,
    favoriteMids,
    emptyPlayer,
  } from './models';
  import { afterAppearance, pressLight, reveal, still } from './motion';
  import Sidebar from './Sidebar.svelte';
  import Settings from './Settings.svelte';
  import Collection from './Collection.svelte';
  import AudioInfo from './AudioInfo.svelte';
  import Online from './Online.svelte';
  import Modal from './Modal.svelte';
  import Player from './Player.svelte';
  import Cover from './Cover.svelte';
  import TrackMenu from './TrackMenu.svelte';
  import { type MenuTarget, type More, type Quality, qualities, asTrack } from './models';
  import AccountCard from './AccountCard.svelte';
  import { readBookmarks, playlistId, type Bookmark } from './models';

  const emptyCloud: LibrarySync = {
    membership: 'unknown',
    name: '',
    avatar: '',
    favoritesTotal: 0,
    favoritesLimited: false,
    favorites: [],
    playlists: [],
    collected: [],
    limited: false,
  };
  let data = $state.raw<Library>({ tracks: [], playlists: [] }),
    cloud = $state.raw<LibrarySync>(emptyCloud);
  let account = $state(''),
    syncing = $state(false),
    loginOpen = $state(false);
  // Native playback events replace immutable snapshots. A deep proxy here
  // would allocate a reactive signal per ID when the queue is opened.
  let p = $state.raw<Playback>({ ...emptyPlayer });
  let remoteQueue = $state.raw<Track[]>([]);
  let likedIds = $derived(favoriteMids(data, cloud.favorites));
  let trackIndex = $derived.by(() => {
    const index = new Map<number, Track>();
    function add(item: Track) {
      const liked = item.mid ? likedIds.has(item.mid) : item.liked;
      index.set(item.id, liked === item.liked ? item : { ...item, liked });
    }
    for (const item of data.tracks) add(item);
    for (const item of remoteQueue) if (!index.has(item.id)) add(item);
    return index;
  });
  let current = $derived(trackIndex.get(p.queue[p.index]));
  let bookmarks = $state<Bookmark[]>(readBookmarks(localStorage.getItem('qq-lists') || '[]'));
  let routes = $state<Route[]>([{ view: 'home', chart: '26' }]);
  let cursor = $state(0);
  let route = $derived(routes[cursor]);
  let query = $state(''),
    search: HTMLInputElement;
  let menu = $state.raw<MenuTarget>();
  let quality = $state(false),
    expanded = $state(false),
    queueOpen = $state(false);
  let collapsed = $state(false);
  let mini = $state(false),
    resizing = $state(false),
    drop = $state(false);
  let toast = $state<{ msg: string; error: boolean } | null>(null),
    toasting: number;
  let systemDark = $state(window.matchMedia('(prefers-color-scheme: dark)').matches);
  let configured = $state(false);
  let scanning = $state(false),
    chooser = $state(false),
    progress = $state(0);
  let modal = $state<
    'link' | 'download' | 'create' | 'more' | 'delete' | 'forget' | 'logout' | 'info' | null
  >(null);
  let chosen = $state<Track | undefined>(),
    name = $state(''),
    problem = $state(''),
    working = $state(false);
  let pending: (() => void) | undefined;
  let generation = 0;
  let queueVolume = 0.65;
  let saved: Preferences = { ...prefs };
  let saving = Promise.resolve();

  let checking = $state(false);
  let offers = $state<Quality[]>([]);
  let downloading = $state(false);
  let offerSequence = 0;
  const more: More = (item, e, rows) => {
    e.preventDefault();
    if (mini || modal || loginOpen) return;
    const anchor = e.currentTarget as HTMLElement;
    const rect = anchor.getBoundingClientRect();
    const atPointer = e instanceof MouseEvent && e.type === 'contextmenu' && (e.clientX > 0 || e.clientY > 0);
    quality = false;
    menu = {
      item,
      rows,
      anchor,
      x: atPointer ? e.clientX : rect.left + 12,
      y: atPointer ? e.clientY : rect.bottom,
    };
  };
  function menuAction(key: string) {
    if (!menu) return;
    const { item, rows } = menu;
    menu = undefined;
    if (key === 'play') {
      if (queueOpen)
        send(
          item.id === current?.id ? { type: 'toggle' } : { type: 'jump', index: p.queue.indexOf(item.id) },
        );
      else play(item, rows);
    }
    if (key === 'enqueue' || key === 'next') {
      if (item.id < 0 && !remoteQueue.some((s) => s.id === item.id)) remoteQueue = [...remoteQueue, item];
      send({ type: 'enqueue', id: item.id, next: key === 'next' });
      notify(t(key === 'next' ? 'queuedNext' : 'queued'));
    }
    if (key === 'list') show('more', item);
    if (key === 'reveal' && !item.mid) void api.revealFile(item.id).catch(report);
    if (key === 'like') void favorite(item);
    if (key === 'info' && !item.mid) {
      chosen = item;
      modal = 'info';
    }
    if (key === 'forget') show('forget', item);
    if (key === 'remove' && route.view === 'playlist') void changeList(route.id, item, false);
    if (key === 'download') void download(item);
  }
  async function download(item: Track) {
    if (!item.mid) return;
    if (!account) {
      login(() => void download(item));
      return;
    }
    if (downloading) {
      report('downloadBusy');
      return;
    }
    show('download', item);
    checking = true;
    offers = [];
    const seq = ++offerSequence;
    try {
      const list = await api.download(item.id);
      if (seq === offerSequence) offers = list;
    } catch (error) {
      if (seq === offerSequence) problem = errorText(error);
    } finally {
      if (seq === offerSequence) checking = false;
    }
  }
  async function saveDownload(level: Quality) {
    if (!chosen || !offers.includes(level) || downloading) return;
    const id = chosen.id;
    close();
    downloading = true;
    try {
      await api.download(id, level);
      notify(t('downloadComplete'));
    } catch (error) {
      if (error !== 'downloadCancelled') report(error);
    } finally {
      downloading = false;
    }
  }
  function selectQuality(quality: Quality) {
    if (!current?.mid || p.buffering || !p.availableQualities.includes(quality)) return;
    if (p.actualQuality !== quality) send({ type: 'quality', quality });
  }
  function notify(msg: string, error = false) {
    window.clearTimeout(toasting);
    toast = { msg, error };
    toasting = window.setTimeout(() => (toast = null), error ? 5300 : 3350);
  }
  function report(e: unknown) {
    notify(errorText(e), true);
  }
  function send(action: Action) {
    if (['toggle', 'next', 'previous', 'seek'].includes(action.type) && !canTransport(p, current)) return;
    if (!account) {
      const resume = action.type === 'toggle' && !p.playing && !p.buffering && current?.mid;
      const jump = action.type === 'jump' && trackIndex.get(p.queue[action.index])?.mid;
      if (resume || jump) {
        login(() => send(action));
        return;
      }
    }
    void api.play(action).catch(report);
  }
  async function reload() {
    data = await api.library();
  }
  $effect(() => {
    const root = document.documentElement;
    root.lang = prefs.language === 'zh' ? 'zh-CN' : 'en';
    root.dataset.theme = prefs.theme;
    root.dataset.dark = String(prefs.theme === 'dark' || (prefs.theme === 'system' && systemDark));
    root.dataset.glass = String(prefs.glass);
    root.style.setProperty('--blur', prefs.blur * 0.48 + 'px');
    root.dataset.motion = prefs.motion;
    root.dataset.accent = prefs.accent;
    if (configured && desktop) {
      const next = $state.snapshot(prefs);
      if (JSON.stringify(next) === JSON.stringify(saved)) return;
      const before = saved;
      saved = next;
      saving = saving
        .then(async () => {
          // A transparent old snapshot still needs its desktop sample until
          // the circular reveal has completely covered it.
          if (!next.glass) {
            if (before.glass) await afterAppearance();
            if (saved.glass) return;
          }
          await api.configure(next);
        })
        .catch((error) => {
          if (saved === next) {
            saved = before;
            Object.assign(prefs, before);
          }
          report(error);
        });
    }
  });

  function closePanels() {
    expanded = false;
    queueOpen = false;
    menu = undefined;
    quality = false;
  }
  function go(next: Route) {
    closePanels();
    if (JSON.stringify(next) === JSON.stringify(route)) return;
    routes = routes.slice(Math.max(0, cursor - 38), cursor + 1);
    routes.push(next);
    cursor = routes.length - 1;
    query = next.view === 'search' ? next.q : '';
  }
  function move(step: number) {
    if (expanded || queueOpen || menu || quality) {
      closePanels();
      return;
    }
    if (!routes[cursor + step]) return;
    do {
      cursor += step;
      const next = routes[cursor];
      if (next.view !== 'playlist' || data.playlists.some((p) => p.id === next.id)) {
        query = next.view === 'search' ? next.q : '';
        break;
      }
    } while (routes[cursor + step]);
    if (
      route.view === 'playlist' &&
      !data.playlists.some((p) => p.id === (routes[cursor] as { id?: number }).id)
    )
      go({ view: 'local' });
  }
  function submitSearch() {
    const input = query.trim();
    if (!input) {
      search.focus();
      return;
    }
    const playlist = input.startsWith('https://') && playlistId(input);
    if (playlist) {
      go({ view: 'collection', kind: 'detail', mid: playlist, title: '' });
      return;
    }
    if (input.length > 100) {
      report('invalidQuery');
      return;
    }
    go({ view: 'search', q: input, tab: route.view === 'search' ? route.tab : 'song' });
    search.blur();
  }
  function play(item: Track, rows: Track[], force = false) {
    if (!item) return;
    if (!force && current?.id === item.id) {
      send({ type: 'toggle' });
      return;
    }
    if (item.mid && !account) {
      login(() => play(item, rows, force));
      return;
    }
    const ids: number[] = [];
    const online: Track[] = [];
    for (const track of rows) {
      if (!track.id) continue;
      ids.push(track.id);
      if (track.mid) online.push(track);
    }
    const index = ids.indexOf(item.id);
    if (index < 0) return;
    remoteQueue = online;
    send({ type: 'play', ids, index });
  }
  async function favorite(item: Track) {
    try {
      if (item.mid) {
        const pin = data.tracks.find((row) => row.mid === item.mid);
        if (pin?.liked) {
          await api.favorite(pin.id, false);
          notify(t('pinRemoved'));
        } else if (cloud.favorites.some((s) => s.mid === item.mid)) {
          notify(t('unavailableLike'));
          return;
        } else {
          await api.pin(item);
          notify(t('savedToWindnote'));
        }
      } else await api.favorite(item.id, !item.liked);
      await reload();
    } catch (e) {
      report(e);
    }
  }
  function login(after?: () => void) {
    closePanels();
    pending = after;
    loginOpen = true;
  }
  function expired() {
    api.resetCatalog();
    generation++;
    syncing = false;
    account = '';
    cloud = emptyCloud;
  }
  async function sync(quiet = false) {
    if (syncing || !account) return;
    const seq = ++generation;
    try {
      syncing = true;
      const fresh = await api.sync(seq);
      if (seq !== generation) return;
      cloud = fresh;
      if (fresh.name) account = fresh.name;
      if (!quiet)
        notify(
          t('syncedSummary', {
            songs: cloud.favorites.length,
            lists: cloud.playlists.length + cloud.collected.length,
          }),
        );
    } catch (e) {
      if (seq !== generation) return;
      if (e === 'qqSignIn') expired();
      report(e);
    } finally {
      if (seq === generation) syncing = false;
    }
  }
  function setAccount(user: QQProfile) {
    api.resetCatalog();
    account = user.name || t('accountName');
    cloud = { ...emptyCloud, name: user.name, avatar: user.avatar, membership: user.membership };
  }
  async function signedIn(user: QQProfile) {
    setAccount(user);
    loginOpen = false;
    const action = pending;
    pending = undefined;
    await tick();
    action?.();
    void sync();
  }
  async function logout() {
    generation++;
    syncing = false;
    await api.logout();
    api.resetCatalog();
    cloud = emptyCloud;
    account = '';
    pending = undefined;
    remoteQueue = [];
    routes = [{ view: 'home', chart: '26' }];
    cursor = 0;
    query = '';
  }
  function show(which: NonNullable<typeof modal>, track?: Track) {
    closePanels();
    name = '';
    problem = '';
    chosen = track;
    modal = which;
  }
  function close() {
    if (working) return;
    offerSequence++;
    modal = null;
    chosen = undefined;
    problem = '';
  }
  async function attach(id: number, item: Track, add = true) {
    if (item.id < 0 && add) await api.saveToList(id, item);
    else await api.membership(id, item.id, add);
  }
  async function changeList(id: number, item: Track, add: boolean) {
    if (working) return;
    working = true;
    try {
      await attach(id, item, add);
      await reload();
      if (add) notify(t('addedTo', { name: data.playlists.find((p) => p.id === id)?.name || '' }));
      modal = null;
    } catch (e) {
      if (modal) problem = errorText(e);
      else report(e);
    } finally {
      working = false;
    }
  }
  async function submitModal() {
    if (working) return;
    working = true;
    problem = '';
    try {
      if (modal === 'link') {
        const mid = playlistId(name);
        if (!mid) {
          problem = t('invalidList');
          return;
        }
        go({ view: 'collection', kind: 'detail', mid, title: '' });
      } else if (modal === 'create') {
        const id = await api.create(name.trim());
        if (chosen) await attach(id, chosen);
        await reload();
        if (!chosen) go({ view: 'playlist', id });
        else notify(t('addedTo', { name: name.trim() }));
      } else if (modal === 'forget' && chosen) await api.play({ type: 'forget', id: chosen.id });
      else if (modal === 'delete' && route.view === 'playlist') {
        const id = route.id;
        await api.delete(id);
        await reload();
        go({ view: 'local' });
      } else if (modal === 'logout') await logout();
      modal = null;
      chosen = undefined;
    } catch (e) {
      problem = errorText(e);
    } finally {
      working = false;
    }
  }
  async function finishScan(result: Report) {
    scanning = false;
    await reload();
    if (result.added + result.updated > 0) go({ view: 'local' });
    const { added, updated, skipped, filtered } = result;
    notify(
      (result.cancelled ? t('cancelled') + ' · ' : '') + t('scanDone', { added, updated, skipped, filtered }),
    );
  }
  async function addFolder() {
    if (scanning || chooser) return;
    chooser = true;
    try {
      await tick();
      await saving;
      const result = await api.importAudio();
      if (result) await finishScan(result);
    } catch (e) {
      scanning = false;
      report(e);
    } finally {
      chooser = false;
    }
  }
  let shell: HTMLElement;
  function dockBox() {
    return shell.querySelector<HTMLElement>('footer.dock')?.getBoundingClientRect();
  }
  function settleDock(before: DOMRect | undefined) {
    const bar = shell.querySelector<HTMLElement>('footer.dock');
    if (!bar || !before || still() || document.hidden) return;
    const after = bar.getBoundingClientRect();
    const offsetX = (before.left + before.right - after.left - after.right) / 2;
    const offsetY = (before.top + before.bottom - after.top - after.bottom) / 2;
    bar.animate(
      [
        {
          transform:
            'translate(' + offsetX + 'px,' + offsetY + 'px) scaleX(' + before.width / after.width + ')',
          opacity: 0.76,
        },
        { transform: 'none', opacity: 1 },
      ],
      { duration: prefs.motion === 'calm' ? 110 : 205, easing: 'cubic-bezier(.2,.85,.3,1)' },
    );
  }
  async function switchMode() {
    if (resizing || modal || loginOpen) return;
    const target = !mini;
    resizing = true;
    closePanels();
    try {
      if (target && !still() && !document.hidden) {
        const outgoing = shell.querySelector('.workspace')?.animate(
          [
            { opacity: 1, transform: 'none' },
            { opacity: 0, transform: 'translateY(9px) scale(.98)' },
          ],
          { duration: 115, easing: 'ease-in', fill: 'both' },
        );
        await outgoing?.finished;
        const previous = dockBox();
        mini = true;
        await tick();
        settleDock(previous);
        outgoing?.cancel();
      }
      if (desktop) await setMini(target);
      const previous = !target ? dockBox() : undefined;
      mini = target;
      await tick();
      if (!target) settleDock(previous);
      if (!target && !still())
        shell.querySelector('.workspace')?.animate(
          [
            { opacity: 0, transform: 'translateY(10px) scale(.98)' },
            { opacity: 1, transform: 'none' },
          ],
          { duration: 210, easing: 'ease-out' },
        );
    } catch (e) {
      mini = !target;
      report(e);
    } finally {
      resizing = false;
    }
  }
  function windowAction(fn: 'minimize' | 'toggleMaximize' | 'close') {
    if (!desktop) return;

    void getCurrentWindow()[fn]().catch(report);
  }
  function shortcut(e: KeyboardEvent) {
    if (e.key === 'Tab' || e.key.startsWith('Arrow') || e.key === 'Home' || e.key === 'End')
      document.documentElement.removeAttribute('data-pointer');
    if (
      menu ||
      modal ||
      loginOpen ||
      document.querySelector('dialog[open]') ||
      e.defaultPrevented ||
      e.isComposing
    )
      return;
    if (e.key === 'Escape') {
      if (quality) quality = false;
      else if (queueOpen) queueOpen = false;
      else if (expanded) expanded = false;
      else if (mini) void switchMode();
      else if (route.view === 'search') move(-1);
      else {
        query = '';
        search.blur();
      }
      return;
    }
    if (!mini && e.ctrlKey && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      closePanels();
      search.focus();
      search.select();
      return;
    }
    if (e.altKey && ['ArrowLeft', 'ArrowRight'].includes(e.key)) {
      e.preventDefault();
      move(e.key === 'ArrowLeft' ? -1 : 1);
      return;
    }
    const target = e.target as HTMLElement;
    if (target.matches('input:not([type=range]),select,textarea,[contenteditable]')) return;
    if (e.code === 'Space' && !target.closest('button')) {
      e.preventDefault();
      if (!e.repeat) send({ type: 'toggle' });
    }
    if (e.ctrlKey && ['ArrowLeft', 'ArrowRight'].includes(e.key)) {
      e.preventDefault();
      send({ type: e.key === 'ArrowLeft' ? 'previous' : 'next' });
    }
    if (e.ctrlKey && e.key.toLowerCase() === 'm') {
      e.preventDefault();
      if (e.repeat) return;
      if (p.volume > 0) queueVolume = p.volume;
      send({ type: 'volume', value: p.volume ? 0 : queueVolume });
    }
  }
  onMount(() => {
    const scheme = matchMedia('(prefers-color-scheme: dark)');
    let shapeFrame = 0;
    function windowShape() {
      if (!desktop) return;
      if (shapeFrame) return;
      shapeFrame = requestAnimationFrame(() => {
        shapeFrame = 0;
        void getCurrentWindow()
          .isMaximized()
          .then((value) => {
            if (!ended) document.documentElement.toggleAttribute('data-maximized', value);
          })
          .catch(() => {});
      });
    }
    const system = () => (systemDark = scheme.matches);
    const visible = () => {
      if (desktop) api.background(document.hidden).catch(report);
    };
    const off: UnlistenFn[] = [];
    let ended = false;
    window.addEventListener('resize', windowShape);
    windowShape();
    document.addEventListener('visibilitychange', visible);
    const activity = desktop
      ? trackActivity(window, (idle) => void api.memoryIdle(idle).catch(() => {}))
      : null;
    if (activity) off.push(activity);
    scheme.addEventListener('change', system);
    async function begin() {
      if (!desktop) {
        configured = true;
        return;
      }
      const subs = await Promise.all([
        listen<number>('volume', ({ payload }) => {
          if (p.volume !== payload) p = { ...p, volume: payload };
        }),
        listen<
          Pick<LibrarySync, 'name' | 'avatar' | 'membership' | 'favorites'> & {
            sequence: number;
            total: number;
          }
        >('qq-preview', ({ payload: batch }) => {
          if (batch.sequence !== generation || !syncing || !account) return;
          if (batch.name) account = batch.name;
          cloud = {
            ...cloud,
            name: batch.name || cloud.name,
            avatar: batch.avatar || cloud.avatar,
            membership: batch.membership === 'unknown' ? cloud.membership : batch.membership,
            ...(!cloud.favorites.length && {
              favorites: batch.favorites,
              favoritesTotal: batch.total,
              favoritesLimited: true,
            }),
          };
        }),
        listen<Playback>('playback', ({ payload }) => {
          const restored = payload.restored;
          if (
            restored &&
            payload.queue.includes(restored.id) &&
            !remoteQueue.some((x) => x.id === restored.id)
          ) {
            remoteQueue = [...remoteQueue, asTrack(restored, false)];
          }
          if (!payload.queue.length) remoteQueue = [];
          // Give WebView2 an opportunity to release idle UI buffers as the
          // provider starts. The first interaction restores the normal target.
          if (payload.buffering && (payload.queue[payload.index] ?? 0) < 0 && !p.buffering)
            activity?.release();
          p = payload;
        }),
        listen<{ id: number; seconds: number }>('progress', ({ payload }) => {
          if (payload.id === p.queue[p.index]) p = { ...p, position: payload.seconds };
        }),
        listen<string>('player-error', ({ payload }) => {
          if (payload === 'qqSignIn') expired();
          report(payload);
        }),
        listen('library-changed', () => reload().catch(report)),
        listen<Report>('scan-progress', ({ payload }) => {
          scanning = true;
          progress = payload.added + payload.updated;
        }),
        listen<{ Ok?: Report; Err?: string }>('import-finished', ({ payload }) => {
          if (payload.Ok) void finishScan(payload.Ok).catch(report);
          else {
            if (payload.Err !== 'scanBusy') scanning = false;
            report(payload.Err);
          }
        }),
        listen('tauri://drag-enter', () => {
          if (!mini && !loginOpen && !modal) drop = true;
        }),
        listen('tauri://drag-leave', () => (drop = false)),
        listen('tauri://drag-drop', () => (drop = false)),
      ]);
      if (ended) {
        subs.forEach((f) => f());
        return;
      }
      off.push(...subs);
      const [settings, pins] = await Promise.all([api.preferences(), api.bookmarks(bookmarks)]);
      bookmarks = pins;
      saved = settings;
      Object.assign(prefs, settings);
      configured = true;
      const epoch = generation;
      const [, session] = await Promise.all([
        reload().catch(report),
        api.resume(),
        api.play({ type: 'sync' }).catch(report),
      ]);
      if (session && epoch === generation && !account && !loginOpen && !ended) {
        setAccount(session);
        await sync(true);
      }
    }
    void begin().catch((e) => {
      configured = true;
      report(e);
    });
    return () => {
      ended = true;
      window.removeEventListener('resize', windowShape);
      cancelAnimationFrame(shapeFrame);
      window.clearTimeout(toasting);
      off.forEach((f) => f());
      document.removeEventListener('visibilitychange', visible);
      scheme.removeEventListener('change', system);
    };
  });
</script>

<svelte:window
  onkeydown={shortcut}
  onpointerdowncapture={() => document.documentElement.setAttribute('data-pointer', '')}
  oncontextmenu={(e) => {
    if (!(e.target instanceof HTMLInputElement)) e.preventDefault();
  }}
/>
<div
  class={['shell', { mini, resizing, collapsed }]}
  bind:this={shell}
  {@attach pressLight}
  {@attach scrollbars}
>
  {#snippet controls()}
    <div class="window-buttons">
      <button class="icon" title={t('mini')} aria-label={t('mini')} onclick={switchMode}>
        <PanelsTopLeft size={16} />
      </button>
      <button
        class="icon"
        title={t('minimize')}
        aria-label={t('minimize')}
        onclick={() => windowAction('minimize')}
      >
        <Minus size={16} />
      </button>
      <button
        class="icon"
        title={t('maximize')}
        aria-label={t('maximize')}
        onclick={() => windowAction('toggleMaximize')}
      >
        <Square size={13} />
      </button>
      <button
        class="icon close"
        title={t('hide')}
        aria-label={t('hide')}
        onclick={() => windowAction('close')}
      >
        <X size={17} />
      </button>
    </div>
  {/snippet}
  {#if expanded && current && !mini}<div class="full-controls" data-tauri-drag-region>
      {@render controls()}
    </div>{/if}
  <div class="workspace" hidden={mini} inert={expanded && !!current}>
    <Sidebar
      {collapsed}
      toggleSidebar={() => {
        collapsed = !collapsed;
      }}
      {route}
      {bookmarks}
      {data}
      {cloud}
      {go}
      create={() => show('create')}
      openLink={() => show('link')}
    >
      {#snippet footer()}<div class="account-strip">
          <AccountCard
            {collapsed}
            {account}
            {cloud}
            {syncing}
            login={() => login()}
            logout={() => show('logout')}
            sync={() => sync()}
          />
          <button
            data-no-bloom
            class="icon gear"
            title={t('settings')}
            aria-label={t('settings')}
            aria-pressed={route.view === 'settings'}
            onclick={() => go({ view: 'settings' })}
          >
            <Gear size={19} />
          </button>
        </div>{/snippet}
    </Sidebar>
    <div class="page">
      <header class="top" data-tauri-drag-region>
        <div class="nav-controls">
          <button
            class="icon"
            title={t('back')}
            aria-label={t('back')}
            disabled={cursor === 0 && !expanded && !queueOpen}
            onclick={() => move(-1)}
          >
            <ChevronLeft size={19} />
          </button>
          <button
            class="icon"
            title={t('forward')}
            aria-label={t('forward')}
            disabled={cursor === routes.length - 1}
            onclick={() => move(1)}
          >
            <ChevronRight size={19} />
          </button>
        </div>
        <form
          class="search"
          onpointerleave={(event) => {
            if (event.pointerType === 'mouse' && event.currentTarget.contains(document.activeElement)) {
              (document.activeElement as HTMLElement)?.blur();
            }
          }}
          role="search"
          onsubmit={(e) => {
            e.preventDefault();
            submitSearch();
          }}
        >
          <button class="icon" type="submit" aria-label={t('search')}><Search size={17} /></button>
          <input
            type="text"
            placeholder={t('searchPlaceholder')}
            aria-label={t('search')}
            bind:this={search}
            bind:value={query}
            autocomplete="off"
            spellcheck="false"
            autocapitalize="none"
          />
          {#if query}
            <button
              type="button"
              class="icon"
              aria-label={t('clearSearch')}
              onclick={() => {
                query = '';
                search.focus();
              }}
            >
              <X size={16} />
            </button>
          {/if}
        </form>
        <div class="grow" data-tauri-drag-region></div>
        {@render controls()}
      </header>
      <main>
        {#key route.view}
          <div class="content" in:reveal={{ dx: 9, dy: 0, scale: 1 }}>
            {#if route.view === 'settings'}
              <Settings
                {account}
                avatar={cloud.avatar}
                busy={syncing}
                login={() => login()}
                sync={() => sync()}
                logout={() => show('logout')}
                membership={cloud.membership}
              />
            {:else if configured || !desktop}
              <Collection
                obscured={mini || expanded}
                {route}
                {data}
                {cloud}
                {likedIds}
                {account}
                {expired}
                {p}
                {scanning}
                {syncing}
                {go}
                {play}
                {favorite}
                {more}
                login={() => login()}
                {addFolder}
                sync={() => sync()}
                removeList={() => show('delete')}
                {current}
              />
            {/if}
          </div>
        {/key}
      </main>
    </div>
  </div>

  <Player
    player={p}
    track={current}
    {trackIndex}
    {more}
    membership={cloud.membership}
    {selectQuality}
    {send}
    {favorite}
    {mini}
    restore={switchMode}
    bind:expanded
    bind:queueOpen
    bind:quality
  />
  {#if menu}
    <TrackMenu
      target={menu}
      playing={current?.id === menu.item.id && (p.playing || p.buffering)}
      active={current?.id === menu.item.id}
      queued={p.queue.includes(menu.item.id)}
      inList={route.view === 'playlist' && !queueOpen}
      action={menuAction}
      close={() => (menu = undefined)}
    />
  {/if}
  {#if drop && !mini}
    <div class="drop" in:reveal><FolderPlus size={37} />{t('drop')}</div>
  {/if}
  {#if scanning && !mini}
    <div class="toast flex" role="status" in:reveal>
      <LoaderCircle class="loader" size={17} />{t('scanning', { count: progress })}
      <button
        class="icon"
        aria-label={t('stopScan')}
        title={t('stopScan')}
        onclick={() => api.cancelScan().catch(report)}
      >
        <X size={15} />
      </button>
    </div>
  {:else if toast && (!mini || toast.error)}
    {#key toast}
      <div
        class={['toast', 'flex', { error: toast.error }]}
        role="status"
        aria-live="polite"
        in:reveal={{ dy: 12 }}
        out:reveal={{ dy: 7 }}
      >
        {#if toast.error}<CircleAlert size={18} />{:else}<Check size={17} />{/if}
        <span>{toast.msg}</span>
        <button aria-label={t('dismiss')} class="icon" onclick={() => (toast = null)}>
          <X size={15} />
        </button>
      </div>
    {/key}
  {/if}

  {#if loginOpen}
    <Online
      close={() => {
        pending = undefined;
        loginOpen = false;
      }}
      {signedIn}
    />
  {:else if modal === 'info' && chosen}
    <AudioInfo id={chosen.id} {close} />
  {:else if modal === 'download' && chosen}
    <Modal title={t('downloadQuality')} {close}>
      <div class="flex summary">
        <Cover track={chosen} size={46} />
        <div class="grow stack">
          <strong class="ellipsis">{chosen.title}</strong><small class="ellipsis">
            {artistName(chosen.artist)}
          </small>
        </div>
      </div>
      <div class="export">
        {#each qualities as q}<button
            disabled={checking || !offers.includes(q)}
            onclick={() => saveDownload(q)}
          >
            <span class="grow">{t(q)}</span>{#if offers.includes(q)}<Download size={16} />{/if}
          </button>{/each}
      </div>
      {#if checking}<small class="flex"><LoaderCircle class="loader" size={15} />{t('checking')}</small>
      {:else if problem}<small role="alert">{problem}</small>
      {:else if !offers.length}<small>
          {t(chosen.vipDownload && cloud.membership === 'regular' ? 'vipDownload' : 'downloadUnavailable')}
        </small>{/if}
    </Modal>
  {:else if modal}
    {const listId = $derived(route.view === 'playlist' ? route.id : null)}
    {const listName = $derived(data.playlists.find((x) => x.id === listId)?.name || '')}
    <Modal
      title={t(
        modal === 'link'
          ? 'openList'
          : modal === 'create'
            ? 'addPlaylist'
            : modal === 'delete'
              ? 'deleteList'
              : modal === 'logout'
                ? 'signOut'
                : modal === 'forget'
                  ? 'removeFromLibrary'
                  : 'addToList',
      )}
      {close}
    >
      {#if modal === 'more' && chosen}
        {const track = $derived(chosen)}
        <div class="flex summary">
          <Cover {track} size={45} />
          <div class="stack grow">
            <strong class="ellipsis">{track.title}</strong><small class="ellipsis">
              {artistName(track.artist)}
            </small>
          </div>
          <button
            class={['icon', { liked: track.liked }]}
            title={t(track.liked ? 'removeFavorite' : 'addFavorite')}
            aria-label={t(track.liked ? 'removeFavorite' : 'addFavorite')}
            onclick={() => {
              close();
              void favorite(track);
            }}
          >
            <Heart size={17} fill={track.liked ? 'currentColor' : 'none'} />
          </button>
        </div>

        <div class="picker" {@attach scrollList}>
          <button onclick={() => show('create', track)}><Plus size={17} />{t('addPlaylist')}</button>
          {#each data.playlists as item (item.id)}
            {const id = $derived(track.mid ? data.tracks.find((row) => row.mid === track.mid)?.id : track.id)}
            {const has = $derived(item.tracks.includes(id || 0))}
            <button disabled={working || has} onclick={() => changeList(item.id, track, true)}>
              <ListMusic size={17} /><span class="ellipsis grow">{item.name}</span>{#if has}<Check
                  size={16}
                />{/if}
            </button>
          {/each}
        </div>
        {#if listId !== null || !track.mid}
          <div class="danger-actions" {@attach scrollList}>
            {#if listId !== null}<button
                disabled={working}
                onclick={() => listId && changeList(listId, track, false)}
              >
                <ListMinus size={17} />{t('removeFromList')}
              </button>{/if}
            {#if !track.mid}<button class="danger" disabled={working} onclick={() => show('forget', track)}>
                <Trash2 size={16} />{t('removeFromLibrary')}
              </button>{/if}
          </div>
        {/if}
      {:else}
        <form
          onsubmit={(e) => {
            e.preventDefault();
            void submitModal();
          }}
        >
          {#if modal === 'link'}
            <input
              class="field"
              aria-label={t('listLink')}
              placeholder={t('listLink')}
              bind:value={name}
              oninput={() => (problem = '')}
            />
          {:else if modal === 'create'}
            <input
              class="field"
              aria-label={t('playlistName')}
              placeholder={t('createHint')}
              bind:value={name}
              maxlength="50"
            />
          {:else if modal === 'forget'}
            <p>{t('removeHint', { title: chosen?.title || '' })}</p>
          {:else if modal === 'delete'}
            <p>{t('confirmList', { name: listName })}</p>
          {:else}<p>{t('logoutHint')}</p>{/if}
          <div class="flex buttons">
            <button class="pill" type="button" disabled={working} onclick={close}>{t('cancel')}</button>
            <button
              class={['pill', 'main', { red: modal !== 'create' && modal !== 'link' }]}
              type="submit"
              disabled={working || ((modal === 'link' || modal === 'create') && !name.trim())}
            >
              {#if working}<LoaderCircle class="loader" size={16} />{/if}
              {t(
                modal === 'link'
                  ? 'openList'
                  : modal === 'create'
                    ? 'create'
                    : modal === 'logout'
                      ? 'signOut'
                      : modal === 'forget'
                        ? 'remove'
                        : 'deleteList',
              )}
            </button>
          </div>
        </form>
      {/if}
      {#if problem}<p class="danger" role="alert">{problem}</p>{/if}
    </Modal>
  {/if}
</div>

<style>
  .shell {
    position: relative;
    isolation: isolate;
    display: flex;
    flex-direction: column;
    height: 100%;
    width: 100%;

    border-radius: 18px;
    clip-path: inset(0 round 18px);
    background:
      url('./assets/grain.png') repeat,
      radial-gradient(ellipse at 5% 0%, color-mix(in srgb, var(--p3) 22%, transparent), transparent 55%),
      radial-gradient(ellipse at 12% 100%, color-mix(in srgb, var(--p1) 20%, transparent), transparent 48%),
      linear-gradient(155deg, var(--sidebar), var(--ground));
    transition: background-color 0.3s;
    overflow: hidden;
  }
  :global(:root[data-maximized]) .shell:not(.mini) {
    border-radius: 0;
    clip-path: none;
  }
  .shell.mini {
    padding: 0;
    gap: 0;
    background: transparent;
    clip-path: inset(0 round 20px);
    border-radius: 20px;
  }
  .shell.resizing {
    pointer-events: none;
  }
  .shell.resizing.mini {
    background: linear-gradient(140deg, var(--ground), var(--sidebar));
    justify-content: flex-end;
  }
  .shell.resizing.mini :global(.dock) {
    max-height: 84px;
    max-width: max(460px, calc(100% - var(--side) - 12px));
    align-self: center;
  }
  :global([data-glass='true']) .shell:not(.mini) {
    background:
      url('./assets/grain.png') repeat,
      radial-gradient(ellipse at 0 10%, color-mix(in srgb, var(--p3) 33%, transparent), transparent 56%),
      radial-gradient(ellipse at 86% 100%, color-mix(in srgb, var(--p1) 22%, transparent), transparent 58%),
      linear-gradient(140deg, var(--ground), var(--sidebar));
  }
  .workspace[inert] {
    visibility: hidden;
  }
  .full-controls {
    position: absolute;
    top: 18px;
    right: 10px;
    z-index: 7;
  }
  .shell.collapsed {
    --side: 76px;
  }
  .account-strip {
    position: relative;
    height: var(--dock-space);
    flex: none;
    box-shadow: inset 0 1px var(--line);
  }
  .account-strip .gear {
    position: absolute;
    top: calc(50% - 18px);
    right: 0;
    transition:
      top 320ms var(--ease),
      right 320ms var(--ease),
      background-color var(--tap),
      color var(--tap);
  }
  .collapsed .account-strip .gear {
    top: calc(50% + 3px);
    right: calc(50% - 18px);
  }
  button.gear:enabled:active {
    transform: none;
  }
  button.gear :global(svg) {
    transform-origin: center;
    transform-box: fill-box;
    transition: transform var(--follow);
  }
  button.icon.gear:hover:enabled {
    color: var(--accent-ink);
    background: var(--tint);
    box-shadow: inset 0 0 0 1px var(--ring);
  }
  button.icon.gear:hover:enabled :global(svg) {
    transform: rotate(30deg);
  }
  .export {
    display: flex;
    gap: 8px;
    margin: 15px 0;
  }
  .export button {
    flex: 1;
    background: var(--tint);
    color: var(--accent-ink);
    padding: 12px 8px;
  }
  .export button:hover:enabled {
    background: var(--selected);
  }
  .export button:disabled {
    background: var(--rail);
    color: var(--muted);
  }
  .workspace:not([hidden]) {
    display: grid;
    grid-template-columns: var(--side) minmax(0, 1fr);
    transition: grid-template-columns 320ms var(--ease);
    min-height: 0;
    position: absolute;
    inset: 0;
    grid-template-rows: minmax(0, 1fr);
  }
  .page {
    margin-bottom: var(--dock-space);
    /* A low-alpha dither tile paints into the sheet, with no screen-size overlay. */
    background:
      url('./assets/grain.png') repeat,
      var(--sheet);
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    border-radius: 0 0 0 30px;
    box-shadow: -1px 1px 0 var(--line);
    transition: background-color 0.36s var(--ease);
  }
  .top {
    display: flex;
    align-items: center;
    height: 70px;
    gap: 9px;
    flex-shrink: 0;
    padding: 0 10px 0 calc(var(--pad) - 8px);
  }
  .nav-controls,
  .window-buttons {
    display: flex;
    gap: 1px;
    align-items: center;
  }
  .nav-controls .icon {
    width: 31px;
    height: 31px;
  }
  .nav-controls .icon:disabled {
    opacity: 0.32;
  }
  .search {
    display: flex;
    align-items: center;
    gap: 2px;
    width: 40px;
    min-width: 40px;
    overflow: hidden;
    height: 40px;
    padding: 0 4px;
    border-radius: 20px;
    transition:
      width 275ms var(--ease),
      background-color var(--tap),
      box-shadow var(--tap);
  }
  .search:is(:hover, :focus-within) {
    width: clamp(260px, 31vw, 455px);
    background: var(--hover);
  }
  .search button {
    flex: none;
    width: 32px;
    height: 32px;
    color: var(--muted);
  }
  .search:focus-within {
    background: var(--surface);
    box-shadow:
      0 0 0 2px var(--ring),
      0 4px 14px var(--shade);
  }
  .search input {
    opacity: 0;
    min-width: 0;
    transition: opacity 130ms var(--ease);
    flex: 1;
    outline: none;
    font-size: 13px;
  }
  .search:is(:hover, :focus-within) input {
    opacity: 1;
    transition-delay: 80ms;
  }
  .top > .grow {
    height: 100%;
  }
  .window-buttons button {
    height: 34px;
    width: 34px;
    border-radius: 12px;
  }
  .window-buttons .close:hover {
    background: #ce3741;
    color: white;
  }

  main {
    min-height: 0;
    flex: 1;
    padding: 8px var(--pad) 12px;
  }
  .content {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .drop {
    position: absolute;
    inset: 14px;
    z-index: 20;
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 18px;
    background: var(--menu);
    opacity: 0.96;
    border-radius: 28px;
    border: 2px dashed var(--accent);
    color: var(--accent);
    font-size: 18px;
    pointer-events: none;
  }
  .toast {
    position: absolute;
    bottom: calc(var(--player) + 35px);
    left: 50%;
    translate: -50% 0;
    max-width: min(610px, 92vw);
    width: max-content;
    color: var(--ink);
    background: var(--surface);
    border-radius: 20px;
    box-shadow: var(--float);
    font-size: 13px;
    z-index: 15;
    padding: 6px 8px 6px 16px;
    line-height: 1.52;
  }
  .toast > :global(svg) {
    color: var(--accent);
  }
  .toast.error > :global(svg) {
    color: var(--negative);
  }
  .toast .icon {
    width: 28px;
    height: 28px;
  }
  .mini .toast {
    bottom: 8px;
  }
  form p {
    line-height: 1.65;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  form .field {
    width: 100%;
  }
  form .buttons {
    justify-content: flex-end;
    margin-top: 23px;
  }
  .red {
    background: #b33444;
    color: white;
  }

  .picker,
  .danger-actions {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 3px;
    max-height: 200px;
    overflow: auto;
  }
  .picker button,
  .danger-actions button {
    height: 41px;
    justify-content: flex-start;
    padding: 0 13px;
    gap: 12px;
    text-align: left;
  }
  .picker button:enabled:hover,
  .danger-actions button:hover {
    background: var(--hover);
  }
  .danger-actions {
    border-top: 1px solid var(--line);
    margin-top: 12px;
    padding-top: 11px;
  }
  .summary {
    background: var(--hover);
    padding: 10px;
    border-radius: 16px;
  }
  p.danger {
    margin-top: 12px;
    font-size: 13px;
  }
  @media (max-width: 1050px) {
    .top {
      gap: 5px;
    }
    .search {
      flex-shrink: 1;
    }

    .window-buttons button {
      width: 32px;
    }
  }
  @media (max-height: 655px) {
    .top {
      height: 57px;
    }
    main {
      padding-top: 3px;
      padding-bottom: 7px;
    }
  }
</style>
