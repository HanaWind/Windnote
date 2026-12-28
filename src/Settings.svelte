<script lang="ts">
  import { scrollList } from './scroll';
  import {
    Languages,
    Palette,
    Orbit,
    Timer,
    AudioLines,
    UserRound,
    Check,
    RefreshCw,
    LogOut,
    ScanQrCode,
    Disc3,
    Blend,
    Sun,
    Moon,
    Monitor,
    Layers2,
    HardDrive,
    Trash2,
    LoaderCircle,
  } from '@lucide/svelte';
  import { changeAppearance } from './motion';
  import { onDestroy, onMount } from 'svelte';
  import { api, desktop } from './bridge';
  import { t, prefs, errorText } from './i18n.svelte';
  import { qualities, type Membership, type Accent } from './models';
  import Segments from './Segments.svelte';
  import Avatar from './Avatar.svelte';
  let {
    account,
    avatar,
    busy,
    membership,
    login,
    sync,
    logout,
  }: {
    account: string;
    avatar: string;
    busy: boolean;
    membership: Membership;
    login: () => void;
    sync: () => void;
    logout: () => void;
  } = $props();
  const accents: Accent[] = ['space', 'glow', 'north', 'cold'];
  const themes = [
    { id: 'light', icon: Sun },
    { id: 'dark', icon: Moon },
    { id: 'system', icon: Monitor },
  ] as const;
  const names = { space: 'Soft Space', glow: 'Under Glow', north: 'North Glow', cold: 'Cold Front' };
  const durations = { noFilter: 0, thirtySeconds: 30, sixtySeconds: 60 } as const;
  let blurValue = $state(prefs.blur);
  let frame = 0;
  function previewBlur(value: number) {
    blurValue = value;
    if (frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      if (desktop && prefs.glass) void api.previewBlur(blurValue).catch(() => {});
    });
  }
  function commitBlur() {
    if (frame && desktop && prefs.glass && blurValue === prefs.blur) {
      void api.previewBlur(blurValue).catch(() => {});
    }
    cancelAnimationFrame(frame);
    frame = 0;
    prefs.blur = blurValue;
  }
  onDestroy(commitBlur);
  let bytes = $state<number | null>(null);
  let operation = $state<'read' | 'clear' | null>(null);
  let cacheError = $state<unknown>();
  let cleared = $state(false);
  async function updateCache(action: 'read' | 'clear') {
    if (operation) return;
    operation = action;
    cacheError = undefined;
    cleared = false;
    try {
      bytes = await (action === 'clear' ? api.clearCache() : api.cacheSize());
      cleared = action === 'clear';
    } catch (error) {
      cacheError = error;
    } finally {
      operation = null;
    }
  }
  function formatCache(value: number) {
    if (value < 1024) return value + ' B';
    const step = Math.min(Math.floor(Math.log2(value) / 10), 3);
    return (value / 1024 ** step).toFixed(1) + ' ' + ['B', 'KiB', 'MiB', 'GiB'][step];
  }
  onMount(() => {
    if (desktop) void updateCache('read');
  });
</script>

<section class="settings">
  <header>
    <h1>{t('settings')}</h1>
  </header>
  <div class="scroll" {@attach scrollList}>
    <div class="block user-block">
      <div class="setting profile">
        {#if account}<Avatar url={avatar} name={account} size={43} />{:else}<div class="circle">
            <UserRound size={20} />
          </div>{/if}
        <div class="grow stack">
          <strong class="ellipsis">{account || t('provider')}</strong><small>
            {account ? t(membership) : t('loginHint')}
          </small>
        </div>
        {#if account}
          <span class="action">
            <button class="icon" aria-label={t('sync')} disabled={busy} onclick={sync}>
              <RefreshCw size={17} class={busy ? 'loader' : ''} />
            </button>
            <span role="tooltip">{t('sync')}</span>
          </span>
          <span class="action">
            <button class="icon danger" aria-label={t('signOut')} onclick={logout}>
              <LogOut size={17} />
            </button>
            <span role="tooltip">{t('signOut')}</span>
          </span>
        {:else}
          <button class="pill main" onclick={login}><ScanQrCode size={16} />{t('scan')}</button>
        {/if}
      </div>
    </div>
    <h3>{t('look')}</h3>
    <div class="block">
      <div class="samples" data-no-bloom role="group" aria-label={t('accent')}>
        {#each accents as name}
          <button
            class="choice"
            data-accent={name}
            aria-pressed={prefs.accent === name}
            onclick={() => {
              if (prefs.accent !== name)
                changeAppearance(() => {
                  prefs.accent = name;
                });
            }}
            aria-label={t(name)}
            title={names[name]}
          >
            <span class="swatch">
              {#if prefs.accent === name}<span class="check"><Check size={14} /></span>{/if}
            </span>
            <span>{names[name]}</span>
          </button>
        {/each}
      </div>
      <div class="setting">
        <Palette size={18} /><span class="grow">{t('theme')}</span>
        <div class="options theme-options" data-no-bloom>
          {#each themes as { id, icon: Icon }}
            <button
              aria-pressed={prefs.theme === id}
              onclick={() => {
                if (prefs.theme !== id)
                  changeAppearance(() => {
                    prefs.theme = id;
                  });
              }}
            >
              <Icon size={15} />{t(id)}
            </button>
          {/each}
        </div>
      </div>
      <div class="setting">
        <Layers2 size={18} /><span class="grow">{t('finish')}</span>
        <div class="selection" data-no-bloom>
          <Segments
            label={t('finish')}
            value={prefs.glass ? 'glass' : 'plain'}
            options={['plain', 'glass']}
            onchange={(v) => {
              if (prefs.glass !== (v === 'glass'))
                changeAppearance(async () => {
                  prefs.glass = v === 'glass';
                  if (desktop && prefs.glass) await api.previewBlur(prefs.blur).catch(() => {});
                });
            }}
          />
        </div>
      </div>
      {#if prefs.glass}
        <div class="setting blur">
          <Blend size={18} /><span class="grow">{t('blur')}</span>
          <div class="selection slider">
            <input
              type="range"
              min="0"
              max="100"
              step="1"
              aria-label={t('blur')}
              value={blurValue}
              oninput={(e) => previewBlur(e.currentTarget.valueAsNumber)}
              onchange={commitBlur}
              onpointercancel={commitBlur}
            />
            <output>{blurValue}%</output>
          </div>
        </div>{/if}
      <div class="setting">
        <Orbit size={18} /><span class="grow">
          {t('motion')}<small class="reduced">{t('reduced')}</small>
        </span>
        <div class="selection">
          <Segments
            value={prefs.motion}
            options={['fluid', 'calm', 'off']}
            onchange={(v) => (prefs.motion = v)}
            label={t('motion')}
          />
        </div>
      </div>
      <div class="setting">
        <Languages size={18} /><span class="grow">{t('language')}</span>
        <div class="selection">
          <Segments
            value={prefs.language}
            options={['zh', 'en']}
            onchange={(v) => (prefs.language = v)}
            label={t('language')}
          />
        </div>
      </div>
    </div>
    <h3>{t('behavior')}</h3>
    <div class="block">
      <div class="setting">
        <Disc3 size={19} /><span class="grow">{t('coverStyle')}</span>
        <div class="selection">
          <Segments
            value={prefs.artwork}
            options={['square', 'disc']}
            onchange={(v) => (prefs.artwork = v)}
            label={t('coverStyle')}
          />
        </div>
      </div>
      <div class="setting">
        <AudioLines size={19} /><span class="grow" title={t('preferFromNext')}>
          {t('preferredQuality')}
        </span>
        <div class="selection qualities" title={t('preferFromNext')}>
          <Segments
            label={t('preferredQuality')}
            value={prefs.quality}
            options={qualities}
            onchange={(v) => (prefs.quality = v)}
          />
        </div>
      </div>
      <div class="setting">
        <Timer size={19} /><span class="grow" title={t('minNote')}>{t('minDuration')}</span>
        <div class="selection lengths" title={t('minNote')}>
          <Segments
            label={t('minDuration')}
            value={prefs.minSeconds === 60
              ? 'sixtySeconds'
              : prefs.minSeconds === 30
                ? 'thirtySeconds'
                : 'noFilter'}
            options={['noFilter', 'thirtySeconds', 'sixtySeconds']}
            onchange={(v) => (prefs.minSeconds = durations[v])}
          />
        </div>
      </div>
    </div>
    <h3>{t('storage')}</h3>
    <div class="block">
      <div class="setting cache">
        <HardDrive size={19} />
        <span class="grow">{t('playbackCache')}</span>
        <div class="flex tools">
          <output class={['numbers', { danger: !!cacheError }]} aria-live="polite">
            {#if cacheError}{errorText(cacheError)}
            {:else}{#if cleared}<Check size={14} aria-label={t('cacheCleared')} />{/if}
              {bytes == null ? '—' : formatCache(bytes)}{/if}
          </output>
          <button
            class="icon"
            title={t('refresh')}
            aria-label={t('refresh')}
            disabled={!!operation}
            onclick={() => updateCache('read')}
          >
            <RefreshCw size={15} class={operation === 'read' ? 'loader' : ''} />
          </button>
          <button class="pill" disabled={!!operation || !bytes} onclick={() => updateCache('clear')}>
            {#if operation === 'clear'}<LoaderCircle size={15} class="loader" />{t('cacheClearing')}
            {:else}<Trash2 size={15} />{t('clearCache')}{/if}
          </button>
        </div>
      </div>
    </div>
  </div>
</section>

<style>
  .cache output.danger {
    color: var(--negative);
    white-space: normal;
  }
  .cache .tools {
    min-width: 0;
    gap: 6px;
  }
  .cache output {
    width: auto;
    color: var(--accent-ink);
  }
  .cache .pill:hover:enabled {
    color: var(--negative);
  }
  .settings {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  header {
    padding: 2px 0 17px;
  }
  .scroll {
    overflow-y: auto;
    padding: 2px 6px 26px;
    margin: 0 -6px;
    scrollbar-gutter: stable;
  }
  .block {
    display: grid;
    border-radius: 22px;
    background: var(--tile);
    box-shadow: 0 0 0 1px var(--line);
    overflow: hidden;
  }
  .setting {
    display: flex;
    align-items: center;
    gap: 13px;
    min-height: 61px;
    padding: 10px 19px;
    font-weight: 490;
  }
  .setting > :global(svg) {
    color: var(--accent-ink);
  }
  .setting + .setting,
  .samples + .setting {
    border-top: 1px solid var(--line);
  }
  .block.user-block {
    overflow: visible;
  }
  .action {
    position: relative;
  }
  .action .danger:hover {
    color: var(--negative);
    background: color-mix(in srgb, var(--negative) 12%, transparent);
  }
  .action [role='tooltip'] {
    display: block;
    position: absolute;
    z-index: 2;
    right: 0;
    top: calc(100% + 6px);
    width: max-content;
    pointer-events: none;
    padding: 7px 12px;
    border-radius: 12px;
    color: var(--ink);
    font-size: 12px;
    box-shadow: var(--raised);
    background: var(--menu);
    opacity: 0;
    visibility: hidden;
    transform: translateY(-4px);
    transition:
      opacity 150ms ease,
      transform 200ms var(--ease),
      visibility 150ms;
  }
  .action:hover [role='tooltip'],
  .action:has(:focus-visible) [role='tooltip'] {
    transform: none;
    opacity: 1;
    visibility: visible;
  }
  .profile {
    border-radius: inherit;
    background: linear-gradient(100deg, var(--tint), transparent);
    padding: 15px 19px;
  }
  .profile strong {
    font-size: 15px;
  }
  .circle {
    border-radius: 50%;
    height: 42px;
    width: 42px;
    background: var(--accent);
    color: var(--on);
    display: grid;
    place-items: center;
  }
  h3 {
    margin: 23px 0 12px 4px;
  }
  .samples {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 16px;
    padding: 19px 19px 13px;
  }
  .choice {
    flex-direction: column;
    gap: 9px;
    font-size: 12.5px;
    font-weight: 540;
    color: var(--muted);
    overflow: visible;
  }
  .choice[aria-pressed='true'] {
    color: var(--accent-ink);
    font-weight: 690;
  }
  .swatch {
    position: relative;
    display: block;
    width: 100%;
    height: clamp(61px, 6vw, 90px);
    border-radius: 14px;
    background: var(--sample);
    box-shadow: inset 0 0 0 1px var(--line);
    transition:
      transform var(--follow),
      box-shadow var(--tap);
  }
  .choice[aria-pressed='true'] .swatch {
    box-shadow: var(--selection-glow);
  }
  .choice:hover .swatch {
    transform: translateY(-2px);
  }
  .check {
    position: absolute;
    bottom: 8px;
    right: 9px;
    display: grid;
    place-items: center;
    width: 21px;
    height: 21px;
    border-radius: 50%;
    background: white;
    color: #182130;
    box-shadow: 0 2px 6px #10102029;
  }
  .selection,
  .options {
    width: clamp(268px, 26vw, 350px);
    flex-shrink: 0;
  }
  .options {
    display: flex;
    gap: 3px;
    padding: 3px;
    background: var(--hover);
    border-radius: 14px;
  }
  .options button {
    border-radius: 11px;
    flex: 1;
    height: 32px;
    font-size: 12px;
    gap: 5px;
    color: var(--muted);
  }
  .options button[aria-pressed='true'] {
    background: var(--surface);
    color: var(--accent-ink);
    box-shadow: 0 1px 7px var(--shade);
    font-weight: 660;
  }
  .options button:hover:enabled {
    background: var(--tint);
  }
  .options button:disabled {
    opacity: 0.47;
  }
  .slider {
    display: flex;
    align-items: center;
    gap: 12px;
    justify-content: space-between;
  }
  .slider input {
    flex: 1;
    min-width: 0;
    accent-color: var(--accent);
    cursor: pointer;
  }
  output {
    min-width: 38px;
    text-align: right;
    font-size: 12px;
  }
  .reduced {
    display: none;
  }
  @media (prefers-reduced-motion: reduce) {
    .reduced {
      display: block;
    }
  }
  @media (max-width: 900px) {
    .setting {
      gap: 10px;
      padding: 9px 14px;
    }
    .selection,
    .options {
      width: 265px;
    }
    .samples {
      gap: 13px;
    }
    .options button {
      gap: 3px;
    }
    .profile .pill {
      padding-inline: 12px;
    }
  }
</style>
