<script lang="ts">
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
    LockKeyhole,
  } from '@lucide/svelte';
  import { t, prefs } from './i18n.svelte';
  import {
    qualities,
    qualityEnabled,
    type Quality,
    type Playback,
    type Membership,
    type Accent,
  } from './models';
  import DurationFilter from './DurationFilter.svelte';
  import Segments from './Segments.svelte';
  import Avatar from './Avatar.svelte';
  import logo from '../src-tauri/icons/windnote.svg';
  let {
    account,
    avatar,
    busy,
    player,
    online,
    membership,
    login,
    sync,
    logout,
    selectQuality,
  }: {
    account: string;
    avatar: string;
    busy: boolean;
    player: Playback;
    online: boolean;
    membership: Membership;
    login: () => void;
    sync: () => void;
    logout: () => void;
    selectQuality: (q: Quality) => void;
  } = $props();
  const accents: Accent[] = ['space', 'glow', 'north', 'cold'];
  const themes = [
    { id: 'light', icon: Sun },
    { id: 'dark', icon: Moon },
    { id: 'system', icon: Monitor },
  ] as const;
  const names = { space: 'Soft Space', glow: 'Under Glow', north: 'North Glow', cold: 'Cold Front' };
  let blurValue = $state(prefs.blur);
</script>

<section class="settings">
  <header class="flex">
    <h1>{t('settings')}</h1>
    <div class="grow"></div>
    <span class="version"><img src={logo} alt="" />Windnote 0.3.0</span>
  </header>
  <div class="scroll">
    <div class="block">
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
          <button class="pill" disabled={busy} onclick={sync}>
            <RefreshCw size={16} class={busy ? 'loader' : ''} />{t('sync')}
          </button>
          <button class="pill" onclick={logout}><LogOut size={16} />{t('signOut')}</button>
        {:else}
          <button class="pill main" onclick={login}><ScanQrCode size={16} />{t('scan')}</button>
        {/if}
      </div>
    </div>
    <h3>{t('look')}</h3>
    <div class="block">
      <div class="samples" role="group" aria-label={t('accent')}>
        {#each accents as name}
          <button
            class="choice"
            data-accent={name}
            aria-pressed={prefs.accent === name}
            onclick={() => (prefs.accent = name)}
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
        <div class="options theme-options">
          {#each themes as { id, icon: Icon }}
            <button aria-pressed={prefs.theme === id} onclick={() => (prefs.theme = id)}>
              <Icon size={15} />{t(id)}
            </button>
          {/each}
        </div>
      </div>
      <div class="setting">
        <Layers2 size={18} /><span class="grow">{t('finish')}</span>
        <div class="selection">
          <Segments
            label={t('finish')}
            value={prefs.glass ? 'glass' : 'plain'}
            options={['plain', 'glass']}
            onchange={(v) => (prefs.glass = v === 'glass')}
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
              bind:value={blurValue}
              oninput={(e) => {
                const value = e.currentTarget.valueAsNumber;
                document.documentElement.style.setProperty('--blur', value * 0.48 + 'px');
                document.documentElement.style.setProperty('--glass-alpha', 36 + value * 0.32 + '%');
              }}
              onchange={() => (prefs.blur = blurValue)}
              onpointercancel={() => (prefs.blur = blurValue)}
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
        <AudioLines size={19} /><span class="grow">{t('quality')}</span>
        <div class="options qualities" role="group" aria-label={t('quality')}>
          {#each qualities as level}
            {const enabled = $derived(qualityEnabled(player, online, level))}
            <button
              disabled={!enabled}
              title={enabled
                ? t(level)
                : t(online ? 'qualityLocked' : player.queue.length ? 'localQuality' : 'noSelection')}
              aria-pressed={online && player.actualQuality === level}
              onclick={() => selectQuality(level)}
            >
              {#if !enabled}<LockKeyhole size={12} />{/if}{t(level)}
            </button>
          {/each}
        </div>
      </div>
      <div class="setting">
        <Timer size={19} /><span class="grow">{t('minDuration')}</span><DurationFilter />
      </div>
    </div>
  </div>
</section>

<style>
  .settings {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  header {
    padding: 2px 0 17px;
  }
  .version {
    display: flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    color: var(--muted);
  }
  .version img {
    height: 20px;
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
  .profile {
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
