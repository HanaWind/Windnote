<script lang="ts">
  import { Volume1, Volume2, VolumeX } from '@lucide/svelte';
  import { t } from './i18n.svelte';
  let {
    value,
    change,
    large = false,
  }: { value: number; change: (x: number) => void; large?: boolean } = $props();
  let remembered = $state(0.65);
  const percent = $derived(Math.max(0, Math.min(100, Math.round(value * 100))));
  function toggle() {
    if (value > 0) remembered = value;
    change(value <= 0 ? remembered : 0);
  }
</script>

{#snippet speakerIcon()}
  {#if !percent}<VolumeX size={large ? 19 : 16} />{:else if percent < 50}<Volume1
      size={large ? 19 : 16}
    />{:else}<Volume2 size={large ? 19 : 16} />{/if}
{/snippet}

<div class={['volume', { large }]} style:--level={percent + '%'}>
  <button
    class="speaker"
    title={t(value ? 'mute' : 'unmute')}
    aria-label={t(value ? 'mute' : 'unmute')}
    onclick={toggle}
  >
    {@render speakerIcon()}
  </button>
  <div class="fill" aria-hidden="true"><span>{@render speakerIcon()}</span></div>
  <input
    aria-label={t('volume')}
    title={percent + '%'}
    type="range"
    min="0"
    max="100"
    step="1"
    value={percent}
    oninput={(e) => change(Number(e.currentTarget.value) / 100)}
  />
</div>

<style>
  .volume {
    --h: 31px;
    height: var(--h);
    flex-shrink: 1;
    min-width: 86px;
    width: clamp(100px, 10.1vw, 158px);
    position: relative;
    border-radius: 44px;
    background: var(--rail);
    isolation: isolate;
    display: flex;
    align-items: center;
    transition: transform var(--follow);
  }
  .large {
    --h: 40px;
    width: 100%;
  }
  .fill {
    position: absolute;
    left: 0;
    top: 0;
    bottom: 0;
    width: var(--level);
    overflow: hidden;
    z-index: 2;
    border-radius: inherit;
    background: var(--accent);
    pointer-events: none;
    transition: width 100ms var(--ease);
  }
  .volume:active .fill {
    transition: none;
  }
  .fill span {
    display: grid;
    place-items: center;
    width: var(--h);
    height: var(--h);
    color: var(--on);
  }
  .speaker {
    border-radius: 50%;
    width: var(--h);
    height: var(--h);
    color: var(--ink);
    z-index: 1;
  }
  .speaker:focus-visible {
    outline: none;
  }
  .speaker:hover {
    background: #0001;
  }
  input {
    width: calc(100% - var(--h) + 9px);
    height: 100%;
    margin-left: -4px;
    margin-right: -5px;
    opacity: 0;
    z-index: 0;
  }
  :global(:root:not([data-pointer])) .volume:has(:focus-visible) {
    box-shadow: var(--selection-glow);
  }
  .volume:has(input:hover) {
    transform: scaleY(1.05);
  }
</style>
