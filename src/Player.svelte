<script lang="ts">
  import { scrollList } from './scroll';
  import { pace } from './playback-motion';
  import { tick } from 'svelte';
  import { prefersReducedMotion } from 'svelte/motion';
  import {
    Play,
    Pause,
    SkipBack,
    SkipForward,
    Repeat,
    Repeat1,
    Shuffle,
    Heart,
    ListMusic,
    ChevronUp,
    ChevronDown,
    LoaderCircle,
    Maximize2,
    X,
    Check,
    AudioLines,
  } from '@lucide/svelte';
  import { artistName, prefs, t } from './i18n.svelte';
  import {
    clock,
    canTransport,
    type Action,
    type Mode,
    type Track,
    type Playback,
    type More,
    type Membership,
    type QQText,
    hasText,
    qualityEnabled,
    type Quality,
    parseLrc,
    activeLine,
  } from './models';
  import { api } from './bridge';
  import { panelZoom, reveal, still } from './motion';
  import Cover from './Cover.svelte';
  import Volume from './Volume.svelte';
  import Tracks from './Tracks.svelte';
  let {
    player: p,
    track,
    trackIndex,
    more,
    membership,
    selectQuality,
    send,
    favorite,
    mini,
    restore,
    expanded = $bindable(),
    queueOpen = $bindable(),
    quality = $bindable(),
  }: {
    player: Playback;
    track?: Track;
    trackIndex: ReadonlyMap<number, Track>;
    more: More;
    membership: Membership;
    selectQuality: (q: Quality) => void;
    send: (a: Action) => void;
    favorite: (track: Track) => void;
    mini: boolean;
    restore: () => void;
    expanded: boolean;
    queueOpen: boolean;
    quality: boolean;
  } = $props();
  let playable = $derived(canTransport(p, track));
  let active = $derived(p.playing || p.buffering);
  let length = $derived(p.duration || track?.duration || 0);
  let draft = $state<number | null>(null);
  let played = $derived(draft ?? p.position);
  let lines = $state.raw<QQText['lines']>([]);
  let providerIndex = $state(-1);
  let hidden = $state(document.hidden);
  let currentId = $derived(track?.id);
  const trackMotion = $derived(
    currentId != null && !hidden && prefs.motion !== 'off' && !prefersReducedMotion.current,
  );
  let remoteMid = $derived(track?.mid);
  let buffering = $derived(p.buffering);
  let timed = $derived(lines.every((row) => row.time !== null));
  let line = $derived(timed ? activeLine(lines as { time: number; text: string }[], played) : providerIndex);
  let lyricsView = $state<HTMLDivElement>();
  let queueView = $state<Tracks>();
  let queueIds = $derived(p.queue);
  let previousVolume = $state<number | null>(null);
  const modes: Mode[] = ['list', 'one', 'shuffle'];
  const levels: Quality[] = ['standard', 'hq', 'sq'];
  function cycle() {
    send({ type: 'mode', mode: modes[(modes.indexOf(p.mode) + 1) % modes.length] });
  }
  function change(volume: number) {
    previousVolume = volume;
    send({ type: 'volume', value: volume });
  }
  $effect(() => {
    if (previousVolume !== null && Math.abs(p.volume - previousVolume) < 0.0001) previousVolume = null;
  });
  $effect(() => {
    currentId;
    draft = null;
  });
  $effect(() => {
    const id = currentId,
      mid = remoteMid;
    lines = [];
    providerIndex = -1;
    if (!id || !expanded || mini || (mid && hidden)) return;
    let cancelled = false,
      timer: number | undefined;
    function accept(rows: QQText['lines']) {
      if (!cancelled) lines = hasText(rows) ? rows : [];
    }
    async function read(attempts = 0) {
      if (cancelled || !mid) return;
      const next = await api.qqLyrics(mid).catch(() => null);
      if (cancelled) return;
      if (!next?.count) {
        if (attempts < 10) timer = window.setTimeout(() => void read(attempts + 1), 500);
        return;
      }
      accept(next.lines);
      providerIndex = next.active;
    }
    if (mid) {
      if (!buffering) void read();
    } else
      void api
        .lyrics(id)
        .then((text) => accept(parseLrc(text)))
        .catch(() => {});
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  });
  // Only untimed lyrics require a provider cursor. Pause the timer with the
  // song and request one fresh cursor when the user seeks while paused.
  const playing = $derived(p.playing);
  const progressRunning = $derived(
    trackMotion && playable && playing && !buffering && draft === null && length > 0 && played < length,
  );
  const pausedPosition = $derived(playing ? null : p.position);
  $effect(() => {
    const mid = remoteMid,
      count = lines.length;
    if (!mid || !count || timed || hidden || mini || !expanded) return;
    const advance = pausedPosition === null;
    let cancelled = false,
      timer: number | undefined;
    async function cursor(id: string) {
      const next = await api.qqLyrics(id, true).catch(() => null);
      if (cancelled || !next?.count) return;
      if (next.count !== count) {
        const fresh = await api.qqLyrics(id).catch(() => null);
        if (cancelled || !fresh) return;
        lines = hasText(fresh.lines) ? fresh.lines : [];
        providerIndex = fresh.active;
        return;
      }
      providerIndex = next.active;
      if (advance) timer = window.setTimeout(() => void cursor(id), 390);
    }
    timer = window.setTimeout(() => void cursor(mid), advance ? 390 : 90);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  });
  let fill: HTMLElement, head: HTMLElement;
  let animations: Animation[] = [];
  let stopRail: (() => void) | undefined;
  function stopProgress() {
    stopRail?.();
    stopRail = undefined;
    for (const animation of animations) animation.cancel();
    animations = [];
  }
  let startAt = 0,
    startPosition = 0,
    runningId: number | undefined,
    previousLength = 0;
  $effect(() => {
    const pos = Math.max(0, Math.min(length, played));
    const id = currentId;
    const running = progressRunning;
    const now = performance.now();
    if (
      running &&
      id === runningId &&
      length === previousLength &&
      animations.length &&
      Math.abs(pos - (startPosition + (now - startAt) / 1000)) < 1.12
    )
      return;
    stopProgress();
    if (!fill || !head) return;
    // Keep the rail's layout stable while the playhead moves.
    // The thumb translates separately so its size stays constant near zero.
    const ratio = pos / (length || 1);
    const bar = `scaleX(${ratio})`;
    const thumb = `translateX(${(ratio - 1) * 100}%)`;
    fill.style.transform = bar;
    head.style.transform = thumb;
    if (!running || pos >= length) return;
    startAt = now;
    startPosition = pos;
    runningId = id;
    previousLength = length;
    const timing: KeyframeAnimationOptions = {
      duration: (length - pos) * 1000,
      fill: 'forwards',
      easing: 'linear',
    };
    animations = [
      fill.animate([{ transform: bar }, { transform: 'scaleX(1)' }], timing),
      head.animate([{ transform: thumb }, { transform: 'translateX(0%)' }], timing),
    ];
    stopRail = pace(...animations);
  });
  $effect(() => stopProgress);
  function shimmer(node: HTMLElement) {
    if (!progressRunning) return;
    const light = node.animate([{ transform: 'translateX(-100%)' }, { transform: 'translateX(100%)' }], {
      duration: prefs.motion === 'calm' ? 2600 : 1400,
      iterations: Infinity,
    });
    const stop = pace(light);
    return () => {
      stop();
      light.cancel();
    };
  }
  $effect(() => {
    if (!playable && expanded) expanded = false;
    if (!track?.mid) quality = false;
  });
  $effect(() => {
    const index = line;
    const box = lyricsView;
    if (!box || index < 0) return;
    void tick().then(() => {
      const activeLine = box.children.item(index) as HTMLElement | null;
      if (activeLine)
        box.scrollTo({
          top: activeLine.offsetTop - (box.clientHeight - activeLine.offsetHeight) / 2,
          behavior: still() ? 'instant' : 'smooth',
        });
    });
  });
  $effect(() => {
    const view = queueView,
      id = currentId;
    if (view && queueOpen && id !== undefined) {
      void tick().then(() => {
        if (queueOpen && view === queueView && id === currentId) view.show(id);
      });
    }
  });
  function open(which: 'queue' | 'lyrics') {
    quality = false;
    if (which === 'queue') queueOpen = !queueOpen;
    else if (playable) {
      queueOpen = false;
      expanded = !expanded;
    }
  }
  // The player lives for the session. Keep time here, not in persistent
  // settings, so unmounting the detail view does not rewind the record.
  // Each keyed cover owns its own cursor. Cleanup of the outgoing element
  // must never write its angle into a different song's animation.
  let record = $derived({ id: currentId, elapsed: 0 });
  function breathe(node: HTMLElement) {
    const glow = node.animate(
      [
        { opacity: 0.25, transform: 'scale(.86)' },
        { opacity: 0.74, transform: 'scale(1.14)' },
      ],
      { duration: 3550, iterations: Infinity, direction: 'alternate', easing: 'ease-in-out' },
    );
    glow.pause();
    $effect(() => {
      if (trackMotion && playing && expanded && !mini) return pace(glow);
    });
    return () => glow.cancel();
  }
  function rememberAngle(node: HTMLElement) {
    const cover = node.querySelector<HTMLElement>('.cover');
    if (!cover || prefs.artwork !== 'disc') return;
    const cursor = record;
    const spin = cover.animate([{ rotate: '0deg' }, { rotate: '360deg' }], {
      duration: 25000,
      iterations: Infinity,
    });
    spin.pause();
    spin.currentTime = cursor.elapsed;
    $effect(() => {
      if (trackMotion && playing && expanded && !mini) return pace(spin);
    });
    return () => {
      cursor.elapsed = Number(spin.currentTime ?? cursor.elapsed) % 25000;
      spin.cancel();
    };
  }
  function seek(seconds: number) {
    stopProgress();
    draft = null;
    if (playable && length > 0) send({ type: 'seek', seconds });
  }
  function jump(item: Track) {
    const index = p.queue.indexOf(item.id);
    if (index >= 0) send(index === p.index ? { type: 'toggle' } : { type: 'jump', index });
  }
  function panLabel(text: HTMLElement) {
    const clip = text.parentElement;
    if (!clip || !trackMotion) return;
    const speed = prefs.motion === 'calm' ? 24 : 34;
    let animation: Animation | undefined;
    let stop: (() => void) | undefined;
    let distance = 0;
    // Observe the intrinsic text width too, so late fonts and artist updates
    // are handled even when the dock's available width stays the same.
    const observer = new ResizeObserver(() => {
      const width = clip.clientWidth;
      const overflow = width > 0 ? Math.max(0, text.offsetWidth - width) : 0;
      if (overflow === distance) return;
      distance = overflow;
      stop?.();
      stop = undefined;
      animation?.cancel();
      if (!distance) return;
      const hold = 750;
      const duration = Math.max(500, (distance / speed) * 1000) + hold * 2;
      const start = 'translateX(0)';
      const end = `translateX(-${distance}px)`;
      // Adjacent half-pauses meet at each turnaround, regardless of length.
      animation = text.animate(
        [
          { transform: start },
          { transform: start, offset: hold / duration },
          { transform: end, offset: 1 - hold / duration },
          { transform: end },
        ],
        { duration, delay: hold, direction: 'alternate', iterations: Infinity },
      );
      stop = pace(animation);
    });
    observer.observe(clip);
    observer.observe(text);
    return () => {
      observer.disconnect();
      stop?.();
      animation?.cancel();
    };
  }
</script>

<svelte:document onvisibilitychange={() => (hidden = document.hidden)} />
{#snippet transport()}
  <div class="transport">
    {#if !mini}
      <button
        class={['icon', 'like', { liked: track?.liked }]}
        disabled={!track}
        title={t(track?.liked ? 'removeFavorite' : 'addFavorite')}
        aria-label={t(track?.liked ? 'removeFavorite' : 'addFavorite')}
        aria-pressed={!!track?.liked}
        onclick={() => track && favorite(track)}
      >
        <Heart size={18} fill={track?.liked ? 'currentColor' : 'none'} />
      </button>
    {/if}
    <button
      class="icon skip"
      disabled={!playable}
      title={t('prev')}
      aria-label={t('prev')}
      onclick={() => send({ type: 'previous' })}
    >
      <SkipBack size={19} fill="currentColor" />
    </button>
    <button
      class="main-action play"
      data-transport="toggle"
      disabled={!playable}
      title={playable ? t(active ? 'pause' : 'play') : t('startHint')}
      aria-label={t(active ? 'pause' : 'play')}
      onclick={() => send({ type: 'toggle' })}
    >
      <span class={['glyph', { running: p.playing, busy: p.buffering }]} aria-hidden="true">
        <span class="start"><Play size={20} fill="currentColor" /></span>
        <span class="pause"><Pause size={20} fill="currentColor" /></span>
        {#if p.buffering}<LoaderCircle size={21} class="loader" />{/if}
      </span>
    </button>
    <button
      class="icon skip"
      disabled={!playable}
      title={t('next')}
      aria-label={t('next')}
      onclick={() => send({ type: 'next' })}
    >
      <SkipForward size={19} fill="currentColor" />
    </button>
    {#if !mini}
      <button class="icon mode" title={t(p.mode)} aria-label={t('mode') + ' · ' + t(p.mode)} onclick={cycle}>
        {#if p.mode === 'shuffle'}<Shuffle size={18} />{:else if p.mode === 'one'}<Repeat1
            size={19}
          />{:else}<Repeat size={19} />{/if}
      </button>
    {/if}
  </div>
{/snippet}

{#if !mini && expanded && track}
  <section
    class="expanded"
    data-tauri-drag-region
    style:--art-color={track.accent || 'var(--accent)'}
    aria-label={t('playing')}
    in:reveal={{ dy: 48, scale: 0.965, duration: 450 }}
    out:reveal={{ dy: 26 }}
  >
    <button
      class="icon down"
      aria-label={t('collapse')}
      title={t('collapse')}
      onclick={() => (expanded = false)}
    >
      <ChevronDown />
    </button>
    {#key track.id}
      <div class="album" in:reveal={{ dy: 10, scale: 0.94 }}>
        <div aria-hidden="true" class="aura" {@attach breathe}></div>
        <div class={['print', { disc: prefs.artwork === 'disc' }]} {@attach rememberAngle}>
          <Cover {track} size={320} />
        </div>
        <h2 title={track.title}>{track.title}</h2>
        <p>{artistName(track.artist)}</p>
      </div>
    {/key}
    {#if lines.length}
      <div class="lyrics" {@attach scrollList} bind:this={lyricsView}>
        {#each lines as item, i}
          {#if item.time !== null}
            <button
              class={['line', { on: line === i }]}
              aria-current={line === i ? 'true' : undefined}
              onclick={() => seek(item.time!)}
            >
              {item.text}
            </button>
          {:else}<p class={['line', { on: line === i }]}>{item.text}</p>{/if}
        {/each}
      </div>
    {:else}
      <div class="no-lyrics">
        <strong>{t('noLyrics')}</strong>
      </div>
    {/if}
  </section>
{/if}
{#if !mini && queueOpen}
  {const queue = $derived(queueIds.map((id) => trackIndex.get(id)).filter((item): item is Track => !!item))}
  <button class="shield" aria-label={t('collapse')} onclick={() => (queueOpen = false)}></button>
  <section class="panel queue" aria-label={t('queue')} transition:panelZoom>
    <div class="flex heading">
      <h2 class="grow">{t('queueCount', { count: p.queue.length })}</h2>
      {#if queue.length}<button class="subtle" onclick={() => send({ type: 'clear' })}>
          {t('clearQueue')}
        </button>{/if}
      <button class="icon" title={t('dismiss')} aria-label={t('dismiss')} onclick={() => (queueOpen = false)}>
        <X size={18} />
      </button>
    </div>
    {#if queue.length}
      <Tracks
        bind:this={queueView}
        compact
        rows={queue}
        {more}
        {membership}
        current={track?.id}
        playing={p.playing}
        buffering={p.buffering}
        play={jump}
        {favorite}
        remove={(index) => send({ type: 'remove', index })}
      />
    {:else}
      <div class="no-lyrics"><ListMusic size={33} /><span>{t('emptyQueue')}</span></div>
    {/if}
  </section>
{/if}

{#if !mini && quality}
  <button class="shield quality-shield" aria-label={t('collapse')} onclick={() => (quality = false)}></button>
  <section class="panel quality" aria-label={t('qualityTitle')} transition:panelZoom>
    <h3>{t('quality')}</h3>
    {#each levels as value}
      {const enabled = $derived(qualityEnabled(p, !!track?.mid, value))}
      <button
        aria-pressed={p.actualQuality === value}
        disabled={!enabled}
        title={enabled ? t(value) : t('qualityLocked')}
        onclick={() => {
          selectQuality(value);
          quality = false;
        }}
      >
        <AudioLines size={16} /><span class="grow">{t(value)}</span>
        {#if p.actualQuality === value}<Check size={16} />{/if}
      </button>
    {/each}
  </section>
{/if}

<footer class={['dock', { mini, full: expanded && !!track && !mini }]} data-tauri-drag-region>
  <div class="now" data-tauri-drag-region>
    {#key track?.id}
      <button
        class="now-button"
        disabled={!playable || mini}
        onclick={() => open('lyrics')}
        title={t(expanded ? 'collapse' : 'showPlayer')}
        aria-expanded={expanded}
        in:reveal={{ dx: -8, dy: 0, scale: 1, duration: 300 }}
      >
        <div class="art">
          <Cover {track} size={mini ? 51 : 52} />{#if !mini && playable}<span>
              <ChevronUp size={19} />
            </span>{/if}
        </div>
        <div class={['stack', { scrolling: trackMotion }]} data-tauri-drag-region={mini ? true : undefined}>
          <strong class="ellipsis" title={track?.title}>
            <span {@attach panLabel}>{track?.title || t('ready')}</span>
          </strong>
          <small class="ellipsis" title={track ? artistName(track.artist) : undefined}>
            <span {@attach panLabel}>
              {p.buffering ? t('connecting') : track ? artistName(track.artist) : t('startHint')}
            </span>
          </small>
        </div>
      </button>
    {/key}
  </div>
  <div class="middle">
    {@render transport()}
    <div class="seek numbers">
      <span>{clock(played)}</span>
      <div class={['line-track', { charging: progressRunning }]}>
        <i aria-hidden="true">
          <b bind:this={fill}><em><span {@attach shimmer}></span></em></b>
          <span class="thumb" bind:this={head}></span>
        </i>
        <input
          aria-label={t('progress')}
          disabled={!playable || length <= 0 || p.buffering}
          type="range"
          min="0"
          max={length || 1}
          step="0.1"
          value={played}
          oninput={(e) => (draft = e.currentTarget.valueAsNumber)}
          onchange={(e) => seek(e.currentTarget.valueAsNumber)}
          onpointercancel={() => (draft = null)}
        />
      </div>
      <span>{clock(length)}</span>
    </div>
  </div>
  <div class="actions">
    {#if mini}
      <button class="icon" title={t('restore')} aria-label={t('restore')} onclick={restore}>
        <Maximize2 size={18} />
      </button>
    {:else}
      {#if track}
        <button
          disabled={!track.mid || p.buffering}
          class="bitrate"
          aria-label={t('quality')}
          title={!track.mid
            ? t('localQuality')
            : p.actualQuality
              ? t('actualQuality', { value: t(p.actualQuality) })
              : t('quality')}
          aria-expanded={quality}
          onclick={() => {
            if (queueOpen) queueOpen = false;
            quality = !quality;
            if (quality) send({ type: 'inspectQuality' });
          }}
        >
          {track.mid && p.actualQuality ? t(p.actualQuality) : t('quality')}
        </button>
      {/if}
      <Volume value={previousVolume ?? p.volume} {change} />
      <button
        class={['icon', { active: queueOpen }]}
        title={t('queueCount', { count: p.queue.length })}
        aria-label={t('queue')}
        aria-expanded={queueOpen}
        onclick={() => open('queue')}
      >
        <ListMusic size={21} />
      </button>
    {/if}
  </div>
</footer>

<style>
  .dock {
    height: var(--player);
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(278px, 1.34fr) minmax(0, 1fr);
    align-items: center;
    padding: 0 calc(var(--pad) - 1px);
    gap: 17px;
    position: relative;
    z-index: 9;
    border-radius: 28px;
    background: var(--bar);
    box-shadow: var(--raised);
    border: 1px solid var(--edge);
  }
  .dock:not(.mini) {
    position: absolute;
    bottom: 12px;
    left: var(--side);
    right: 12px;
    transition:
      left 320ms var(--ease),
      right 320ms var(--ease),
      bottom 320ms var(--ease),
      border-radius var(--follow),
      box-shadow var(--follow);
  }
  .dock.full:not(.mini) {
    left: 0;
    right: 0;
    bottom: 0;
    padding-inline: clamp(22px, 4vw, 72px);
    border-radius: 0;
    box-shadow: none;
    border: none;
    background: transparent;
    backdrop-filter: none;
  }
  .now,
  .actions,
  .transport,
  .now-button,
  .seek {
    display: flex;
    align-items: center;
    min-width: 0;
  }
  .now-button {
    justify-content: flex-start;
    gap: 14px;
    flex-shrink: 1;
  }
  .now-button:disabled {
    opacity: 1;
  }
  .art {
    position: relative;
    overflow: hidden;
    border-radius: 11px;
    flex-shrink: 0;
  }
  .art span {
    position: absolute;
    display: grid;
    place-items: center;
    inset: 0;
    color: white;
    background: #22190760;
    opacity: 0;
    transition: opacity var(--tap);
  }
  .now-button:hover .art span {
    opacity: 1;
  }
  .art span :global(svg) {
    transition: transform 320ms var(--spring);
  }
  .now-button[aria-expanded='true'] .art span :global(svg) {
    transform: rotate(180deg);
  }
  .now-button:focus-visible .art span {
    opacity: 1;
  }
  .now-button strong {
    font-size: 14px;
  }
  .now-button .scrolling .ellipsis {
    text-overflow: clip;
  }
  .now-button .scrolling .ellipsis > span {
    display: block;
    width: max-content;
    pointer-events: none;
  }
  .like {
    color: var(--muted);
  }
  .like.liked {
    color: var(--heart);
  }
  .like.liked :global(svg) {
    animation: pop 0.35s var(--ease);
  }
  .middle {
    width: 100%;
    max-width: 580px;
    margin: auto;
    min-width: 0;
  }
  .transport {
    gap: 12px;
    justify-content: center;
  }
  .play {
    width: 42px;
    height: 42px;
    border-radius: 50%;
    box-shadow: 0 4px 12px var(--tint);
  }
  .play:disabled {
    opacity: 1;
    background: var(--rail);
    color: var(--soft);
    box-shadow: none;
  }
  .play:enabled:hover {
    transform: scale(1.06);
  }
  .play:enabled:active {
    transform: scale(0.93);
  }
  .glyph {
    position: relative;
    width: 22px;
    height: 22px;
    display: grid;
    place-items: center;
  }
  .glyph > span {
    position: absolute;
    display: grid;
    place-items: center;
    inset: 0;
    transition:
      opacity 140ms ease,
      transform 240ms var(--spring);
  }
  .glyph .start {
    transform: translateX(1px);
  }
  .glyph.running .start,
  .glyph.busy .start {
    opacity: 0;
    transform: rotate(34deg) scale(0.45);
  }
  .glyph:not(.running) .pause,
  .glyph.busy .pause {
    opacity: 0;
    transform: rotate(-34deg) scale(0.45);
  }
  .play:has(.running) {
    box-shadow: 0 3px 16px color-mix(in srgb, var(--accent) 22%, transparent);
  }
  .mode {
    color: var(--muted);
  }
  .skip :global(svg),
  .play :global(svg) {
    stroke-width: 1.3;
  }
  .actions {
    --volume-width: clamp(70px, calc(25vw - 178px), 118px);
    justify-content: flex-end;
    gap: clamp(6px, 1.2vw, 18px);
  }
  .actions:has(:global(.volume:hover), :global(.volume :focus-visible), :global(.volume input:active))
    .bitrate {
    translate: calc(0px - var(--volume-width));
  }
  .bitrate {
    transition:
      translate 240ms var(--ease),
      background var(--tap);
    padding: 4px 9px;
    border-radius: 9px;
    font-size: 12px;
    border: 1px solid var(--rail);
    color: var(--muted);
  }
  .bitrate:hover:enabled,
  .bitrate[aria-expanded='true'] {
    color: var(--accent);
    background: var(--tint);
  }
  .seek {
    gap: 10px;
    color: var(--soft);
    font-size: 11px;
    line-height: 1;
    margin-top: 4px;
  }
  .line-track {
    position: relative;
    display: flex;
    align-items: center;
    flex: 1;
    height: 18px;
    min-width: 0;
  }
  .line-track i {
    position: absolute;
    height: 5px;
    left: 0;
    right: 0;
    border-radius: 10px;
    background: var(--rail);
    transition: height var(--tap);
  }
  .line-track b,
  .thumb {
    position: absolute;
    inset: 0;
    border-radius: inherit;
    display: block;
    pointer-events: none;
  }
  .line-track b {
    transform: scaleX(0);
    transform-origin: left center;
    background: var(--accent);
  }
  .line-track em {
    position: absolute;
    inset: 0;
    overflow: hidden;
    border-radius: inherit;
  }
  .thumb:after {
    content: '';
    position: absolute;
    right: 0;
    top: 50%;
    transform: translate(50%, -50%) scale(0);
    width: 11px;
    height: 11px;
    background: var(--accent);
    border-radius: 50%;
    transition: transform var(--follow);
    box-shadow:
      0 0 0 3px var(--menu),
      0 0 0 6px var(--ring);
  }
  .line-track:has(input:enabled):hover i,
  :global(:root:not([data-pointer])) .line-track:has(input:enabled):focus-within i {
    height: 7px;
  }
  .line-track:has(input:enabled):hover .thumb:after,
  :global(:root:not([data-pointer])) .line-track:has(input:enabled):focus-within .thumb:after {
    transform: translate(50%, -50%) scale(1);
  }
  .line-track.charging em span {
    position: absolute;
    inset: 0;
    background: linear-gradient(90deg, transparent 12%, #fff9 76%, transparent);
    opacity: 0.65;
    transition: opacity var(--tap);
  }
  .line-track.charging:hover em span,
  .line-track.charging:has(input:focus-visible) em span {
    opacity: 1;
  }
  .line-track input {
    width: 100%;
    height: 100%;
    opacity: 0;
    position: relative;
  }
  :global(:root:not([data-pointer])) .line-track:focus-within i {
    box-shadow: var(--selection-glow);
  }
  .shield {
    position: absolute;
    inset: 0;
    z-index: 7;
    border-radius: 0;
    cursor: default;
    width: 100%;
    height: 100%;
    background: transparent;
  }
  .shield:enabled:active {
    transform: none;
  }
  .queue,
  .quality {
    position: absolute;
    z-index: 8;
    right: 16px;
    bottom: calc(var(--player) + 23px);
    transform-origin: right bottom;
    display: flex;
    flex-direction: column;
  }
  .queue {
    width: 398px;
    max-width: calc(100vw - 36px);
    height: min(533px, calc(100% - var(--player) - 82px));
    padding: 13px 12px;
    min-height: 206px;
  }
  .heading {
    margin: 0 0 9px 9px;
    gap: 5px;
  }
  .heading h2 {
    font-size: 17px;
  }
  .quality {
    width: 206px;
    padding: 17px;
    right: clamp(46px, 7vw, 96px);
    gap: 4px;
    border-radius: 22px;
  }
  .quality h3 {
    margin: 1px 6px 7px;
  }
  .quality button {
    padding: 10px 12px;
    text-align: left;
  }
  .quality button:disabled {
    color: var(--muted);
    opacity: 0.51;
  }
  .quality button:hover:enabled {
    background: var(--hover);
  }
  .quality button:enabled[aria-pressed='true'] {
    background: var(--tint);
    color: var(--accent-ink);
    font-weight: 600;
  }

  .expanded {
    position: absolute;
    inset: 0;
    z-index: 6;
    display: grid;
    grid-template-columns: 1fr 1fr;
    align-items: center;
    background:
      radial-gradient(
        ellipse at 27% 43%,
        color-mix(in srgb, var(--art-color) 15%, transparent),
        transparent 64%
      ),
      radial-gradient(ellipse at 90% 10%, color-mix(in srgb, var(--p1) 14%, transparent), transparent 50%),
      var(--sheet);
    padding: clamp(32px, 5vh, 70px) 6vw calc(var(--player) + 12px);
    transform-origin: left bottom;

    isolation: isolate;
  }
  .expanded::before {
    content: '';
    position: absolute;
    z-index: -1;
    inset: 0;
    pointer-events: none;
    background: url('./assets/dither.png') repeat;
    opacity: 0.036;
  }
  .album {
    position: relative;
    isolation: isolate;
  }
  .aura {
    position: absolute;
    z-index: -1;
    pointer-events: none;
    width: min(59vw, 77vh, 700px);
    aspect-ratio: 1;
    left: 50%;
    top: calc(50% - 44px);
    translate: -50% -50%;
    background: radial-gradient(
      closest-side,
      var(--art-color),
      color-mix(in srgb, var(--art-color) 52%, transparent) 60%,
      transparent
    );
    opacity: 0.28;
  }
  .down {
    position: absolute;
    left: 22px;
    top: 18px;
    z-index: 3;
  }
  .album {
    display: flex;
    align-items: center;
    flex-direction: column;
    text-align: center;
    gap: 9px;
    min-width: 0;
  }
  .print {
    margin-bottom: 22px;
    box-shadow: 0 25px 52px -18px color-mix(in srgb, var(--art-color) 44%, #0003);
    border-radius: 18%;
    transform: scale(0.94);
    transition: transform 0.55s var(--spring);
    overflow: hidden;
  }
  .print.disc :global(.record) {
    inset: 2%;
    width: 96%;
  }
  .print.disc,
  .print.disc :global(.cover) {
    border-radius: 50%;
  }
  .print.disc {
    box-shadow:
      0 0 0 9px color-mix(in srgb, var(--base) 45%, transparent),
      0 0 0 10px var(--line),
      0 25px 56px -18px color-mix(in srgb, var(--art-color) 59%, #0003);
  }
  .print :global(.cover) {
    width: min(34vw, 41vh, 370px);
    height: auto;
  }
  .album h2,
  .album p {
    max-width: 94%;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .album h2 {
    font-size: 23px;
  }
  .album p {
    color: var(--muted);
  }
  .lyrics {
    align-self: center;
    position: relative;
    height: calc(100vh - var(--player) - 95px);
    overflow: auto;
    scrollbar-width: none;
    mask-image: linear-gradient(transparent, #000 19%, #000 81%, transparent);
    padding: calc((100vh - var(--player) - 95px) / 2) 0;
  }
  .line {
    display: block;
    text-align: left;
    line-height: 1.7;
    padding: 10px 15px;
    font-size: 18px;
    font-weight: 500;
    color: var(--muted);
    width: 92%;
    transition:
      color 0.35s,
      opacity 0.35s,
      transform var(--follow);
    transform-origin: left;
    opacity: 0.9;
  }
  button.line:hover {
    background: var(--hover);
  }
  .line.on {
    color: var(--accent-ink);
    font-weight: 600;
    opacity: 1;
    transform: scale(1.07);
  }
  .no-lyrics {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 9px;
    color: var(--muted);
    flex: 1;
    text-align: center;
  }

  .mini {
    height: 100%;
    width: 100%;
    border-radius: 20px;
    box-shadow: none;
    border: none;
    overflow: hidden;
    grid-template-columns: minmax(0, 1fr) auto auto;
    padding: 0 13px 7px;
    gap: 12px;
  }
  .mini .transport {
    gap: 5px;
  }
  .mini .now-button {
    gap: 10px;
    pointer-events: none;
  }
  .mini .now {
    height: 100%;
  }
  .mini .seek {
    position: absolute;
    bottom: 3px;
    left: 6%;
    right: 6%;
  }
  .mini .seek > span {
    display: none;
  }
  .mini .line-track {
    height: 16px;
  }
  .mini .thumb:after {
    width: 9px;
    height: 9px;
    box-shadow:
      0 0 0 2px var(--menu),
      0 0 0 4px var(--ring);
  }
  .mini .line-track:has(input:enabled):hover i {
    height: 5px;
  }
  .mini .line-track i {
    height: 3px;
  }
  @media (max-width: 980px) {
    .dock:not(.mini) {
      padding: 0 10px 0 calc(var(--pad) - 1px);
      gap: 9px;
      grid-template-columns: minmax(0, 1fr) minmax(230px, 1.27fr) minmax(0, 1fr);
    }
    .transport {
      gap: 6px;
    }
    .now-button {
      gap: 9px;
    }

    .actions {
      gap: 5px;
    }
    .bitrate {
      padding-inline: 6px;
    }
  }
  @media (max-width: 1080px) {
    .actions {
      gap: 6px;
    }
    .bitrate {
      padding-inline: 5px;
    }
  }
  @media (max-width: 935px) {
    .actions {
      --volume-width: clamp(54px, calc(19vw - 97px), 78px);
    }
    .actions :global(.icon) {
      width: 30px;
    }
    .dock:not(.full, .mini):has(
        :global(.volume:hover),
        :global(.volume :focus-visible),
        :global(.volume input:active)
      )
      .middle {
      translate: -10px;
    }
    .middle {
      transition: translate 240ms var(--ease);
    }
  }
  @media (max-width: 865px) {
    .now .art {
      width: 39px;
      height: 39px;
      display: grid;
      place-content: center;
    }
    .actions {
      gap: 2px;
    }
    .now-button {
      gap: 6px;
    }
    .bitrate {
      padding-inline: 4px;
    }
    .transport {
      gap: 2px;
    }
    .seek {
      gap: 5px;
    }
  }
  @media (max-height: 645px) {
    .dock:not(.mini) .play {
      height: 36px;
      width: 36px;
    }
    .seek {
      margin-top: 0;
    }
  }
</style>
