<script lang="ts">
  import { tick } from 'svelte';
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
    MicVocal,
    ChevronUp,
    ChevronDown,
    LoaderCircle,
    Maximize2,
    X,
    Check,
    LockKeyhole,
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
  import { reveal, still } from './motion';
  import Cover from './Cover.svelte';
  import Volume from './Volume.svelte';
  import Tracks from './Tracks.svelte';
  let {
    player: p,
    track,
    queue,
    more,
    membership,
    selectQuality,
    send,
    favorite,
    mini,
    restore,
    drawer = $bindable(),
    quality = $bindable(),
  }: {
    player: Playback;
    track?: Track;
    queue: Track[];
    more: More;
    membership: Membership;
    selectQuality: (q: Quality) => void;
    send: (a: Action) => void;
    favorite: (track: Track) => void;
    mini: boolean;
    restore: () => void;
    drawer: 'lyrics' | 'queue' | null;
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
  let remoteMid = $derived(track?.mid);
  let buffering = $derived(p.buffering);
  let timed = $derived(lines.every((row) => row.time !== null));
  let line = $derived(
    timed ? activeLine(lines as { time: number; text: string }[], played) : providerIndex,
  );
  let lyricsView = $state<HTMLDivElement>();
  let queueView = $state<Tracks>();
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
    if (!id || drawer !== 'lyrics' || mini || (mid && hidden)) return;
    let cancelled = false,
      timer: number | undefined;
    function accept(rows: QQText['lines']) {
      if (!cancelled) lines = hasText(rows) ? rows : [];
    }
    async function read(cursorOnly = false, attempts = 0) {
      if (cancelled || !mid) return;
      const next = await api.qqLyrics(mid, cursorOnly).catch(() => null);
      if (cancelled) return;
      if (!next?.count) {
        if (attempts < 10) timer = window.setTimeout(() => void read(false, attempts + 1), 500);
        return;
      }
      if (cursorOnly && next.count !== lines.length) {
        void read();
        return;
      }
      if (!cursorOnly) accept(next.lines);
      providerIndex = next.active;
      if (lines.length && lines.some((x) => x.time === null))
        timer = window.setTimeout(() => void read(true), 390);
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
  let fill: HTMLElement, head: HTMLElement;
  let animations: Animation[] = [];
  function stopProgress() {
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
    const running = p.playing && !p.buffering && !hidden && draft === null && length > 0 && !still();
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
    // Keep the rail's layout stable while the compositor moves the playhead.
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
  });
  $effect(() => stopProgress);
  $effect(() => {
    if (!playable && drawer === 'lyrics') drawer = null;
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
      id = p.queue[p.index];
    if (view && drawer === 'queue') void tick().then(() => view.show(id));
  });
  function open(which: 'queue' | 'lyrics') {
    if (which === 'lyrics' && !playable) return;
    quality = false;
    drawer = drawer === which ? null : which;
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
</script>

<svelte:document onvisibilitychange={() => (hidden = document.hidden)} />
{#snippet transport()}
  <div class="transport">
    {#if !mini}
      <button
        class="icon mode"
        title={t(p.mode)}
        aria-label={t('mode') + ' · ' + t(p.mode)}
        onclick={cycle}
      >
        {#if p.mode === 'shuffle'}<Shuffle size={18} />{:else if p.mode === 'one'}<Repeat1
            size={19}
          />{:else}<Repeat size={19} />{/if}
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
      {#if p.buffering}<LoaderCircle size={21} class="loader" />{:else if p.playing}<Pause
          size={20}
          fill="currentColor"
        />{:else}<Play size={20} fill="currentColor" />{/if}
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
      <button
        class={['icon', 'mode', { active: drawer === 'lyrics' }]}
        title={t('lyrics')}
        aria-label={t('lyrics')}
        aria-pressed={drawer === 'lyrics'}
        disabled={!playable}
        onclick={() => open('lyrics')}
      >
        <MicVocal size={18} />
      </button>
    {/if}
  </div>
{/snippet}

{#if !mini && drawer === 'lyrics' && track}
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
      onclick={() => (drawer = null)}
    >
      <ChevronDown />
    </button>
    {#key track.id}
      <div class="album" in:reveal={{ dy: 10, scale: 0.94 }}>
        <div class={['print', { disc: prefs.artwork === 'disc', spinning: p.playing && !hidden }]}>
          <Cover {track} size={320} />
        </div>
        <h2 title={track.title}>{track.title}</h2>
        <p>{artistName(track.artist)}</p>
      </div>
    {/key}
    {#if lines.length}
      <div class="lyrics" bind:this={lyricsView}>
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
{:else if !mini && drawer === 'queue'}
  <button class="shield" aria-label={t('collapse')} onclick={() => (drawer = null)}></button>
  <section
    class="panel queue"
    aria-label={t('queue')}
    in:reveal={{ dy: 27, scale: 0.955, duration: 430 }}
    out:reveal={{ dy: 13 }}
  >
    <div class="flex heading">
      <h2 class="grow">{t('queueCount', { count: p.queue.length })}</h2>
      {#if queue.length}<button class="subtle" onclick={() => send({ type: 'clear' })}>
          {t('clearQueue')}
        </button>{/if}
      <button class="icon" title={t('dismiss')} aria-label={t('dismiss')} onclick={() => (drawer = null)}>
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
  <button class="shield quality-shield" aria-label={t('collapse')} onclick={() => (quality = false)}
  ></button>
  <section
    class="panel quality"
    aria-label={t('qualityTitle')}
    in:reveal={{ dy: 14, scale: 0.93 }}
    out:reveal={{ dy: 5 }}
  >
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
        {#if p.actualQuality === value}<Check size={16} />{:else if !enabled}<LockKeyhole size={14} />{/if}
      </button>
    {/each}
  </section>
{/if}

<footer class={['dock', { mini }]} data-tauri-drag-region>
  <div class="now" data-tauri-drag-region>
    {#key track?.id}
      <button
        class="now-button"
        disabled={!playable || mini}
        onclick={() => open('lyrics')}
        title={t('showPlayer')}
        in:reveal={{ dx: -8, dy: 0, scale: 1, duration: 300 }}
      >
        <div class="art">
          <Cover {track} size={mini ? 51 : 52} />{#if !mini && playable}<span>
              <ChevronUp size={19} />
            </span>{/if}
        </div>
        <div class="stack" data-tauri-drag-region={mini ? true : undefined}>
          <strong class="ellipsis" title={track?.title}>{track?.title || t('ready')}</strong>
          <small class="ellipsis">
            {p.buffering ? t('connecting') : track ? artistName(track.artist) : t('startHint')}
          </small>
        </div>
      </button>
    {/key}
    {#if track && !mini}
      <button
        class={['icon', 'like', { liked: track.liked }]}
        aria-label={t(track.liked ? 'removeFavorite' : 'addFavorite')}
        aria-pressed={track.liked}
        onclick={() => track && favorite(track)}
      >
        <Heart size={18} fill={track.liked ? 'currentColor' : 'none'} />
      </button>
    {/if}
  </div>
  <div class="middle">
    {@render transport()}
    <div class="seek numbers">
      <span>{clock(played)}</span>
      <div class="line-track">
        <i aria-hidden="true">
          <b bind:this={fill}><em></em></b><span class="thumb" bind:this={head}></span>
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
            if (drawer === 'queue') drawer = null;
            quality = !quality;
            if (quality) send({ type: 'inspectQuality' });
          }}
        >
          {p.actualQuality ? t(p.actualQuality) : t('quality')}
        </button>
      {/if}
      <Volume value={previousVolume ?? p.volume} {change} />
      <button
        class={['icon', { active: drawer === 'queue' }]}
        title={t('queueCount', { count: p.queue.length })}
        aria-label={t('queue')}
        aria-expanded={drawer === 'queue'}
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
    padding: 0 20px;
    gap: 17px;
    position: relative;
    z-index: 9;
    border-radius: 28px;
    background: var(--bar);
    box-shadow: var(--raised);
    border: 1px solid var(--edge);
    backdrop-filter: blur(32px) saturate(145%);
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
  .now-button:hover .art :global(svg) {
    transform: translateY(-2px);
  }
  .now-button strong {
    font-size: 14px;
  }
  .like {
    margin-left: 7px;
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
  .play :global(.lucide-play) {
    margin-left: 3px;
  }
  .mode {
    color: var(--muted);
  }
  .skip :global(svg),
  .play :global(svg) {
    stroke-width: 1.3;
  }
  .actions {
    justify-content: flex-end;
    gap: clamp(6px, 1.2vw, 18px);
  }
  .bitrate {
    padding: 4px 9px;
    border-radius: 9px;
    font-size: 12px;
    border: 1px solid var(--rail);
    color: var(--muted);
  }
  .bitrate:hover,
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
  .line-track:has(input:enabled):hover em:after {
    content: '';
    position: absolute;
    inset: 0;
    background: linear-gradient(90deg, transparent 12%, #fff9 76%, transparent);
    animation: charge 1.4s linear infinite;
  }
  @keyframes charge {
    from {
      transform: translateX(-100%);
    }
    to {
      transform: translateX(100%);
    }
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
    background: rgb(20 13 2/0.045);
    animation: appear 0.2s;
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
    display: flex;
    flex-direction: column;
    transform-origin: bottom right;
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
    right: clamp(145px, 16vw, 250px);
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
  .quality button[aria-pressed='true'] {
    background: var(--tint);
    color: var(--accent-ink);
    font-weight: 600;
  }

  .expanded {
    position: absolute;
    inset: 0 0 calc(var(--player) + 19px);
    z-index: 6;
    display: grid;
    grid-template-columns: 1fr 1fr;
    align-items: center;
    backdrop-filter: blur(34px) saturate(118%);
    background:
      radial-gradient(
        ellipse at 25% 42%,
        color-mix(in srgb, var(--art-color) 26%, transparent),
        transparent 57%
      ),
      radial-gradient(ellipse at 90% 10%, color-mix(in srgb, var(--p1) 14%, transparent), transparent 50%),
      color-mix(in srgb, var(--tint-base) 97%, transparent);
    padding: clamp(32px, 5vh, 70px) 6vw 16px;
    transform-origin: left bottom;
    border-radius: 0 0 25px 25px;
    isolation: isolate;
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
  .print.disc :global(.cover) {
    animation: record-turn 25s linear infinite paused;
  }
  .print.disc.spinning :global(.cover) {
    animation-play-state: running;
  }
  :global([data-motion='off']) .print.disc :global(.cover) {
    animation: none;
  }
  @media (prefers-reduced-motion: reduce) {
    .print.disc :global(.cover) {
      animation: none;
    }
  }
  @keyframes record-turn {
    to {
      transform: rotate(360deg);
    }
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
    padding: 0 13px;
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
    bottom: 0;
    left: 12px;
    right: 12px;
  }
  .mini .seek > span {
    display: none;
  }
  .mini .line-track {
    height: 11px;
  }
  .mini .line-track i {
    height: 3px;
  }
  @media (max-width: 920px) {
    .dock:not(.mini) {
      padding: 0 12px;
      gap: 9px;
      grid-template-columns: minmax(0, 1fr) minmax(230px, 1.27fr) minmax(0, 1fr);
    }
    .transport {
      gap: 6px;
    }
    .now-button {
      gap: 9px;
    }
    .like {
      margin-left: 2px;
    }
    .actions {
      gap: 5px;
    }
    .bitrate {
      padding-inline: 6px;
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
