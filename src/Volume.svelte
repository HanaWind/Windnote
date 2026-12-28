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
  function adjust(node: HTMLElement) {
    let remainder = 0;
    function wheel(event: WheelEvent) {
      if (event.ctrlKey || !event.deltaY) return;
      event.preventDefault();
      remainder += event.deltaY * (event.deltaMode === 0 ? 0.05 : event.deltaMode === 1 ? 1.5 : 5);
      const delta = Math.trunc(remainder);
      if (!delta) return;
      remainder -= delta;
      const next = Math.max(0, Math.min(100, percent - delta));
      if (next !== percent) change(next / 100);
    }
    node.addEventListener('wheel', wheel, { passive: false });
    return () => node.removeEventListener('wheel', wheel);
  }
</script>

<div class={['volume', { large }]} {@attach adjust} style:--level={percent + '%'}>
  <button
    class="speaker icon"
    title={t(value ? 'mute' : 'unmute')}
    aria-label={t(value ? 'mute' : 'unmute')}
    onclick={toggle}
  >
    {#if !percent}<VolumeX size={19} />{:else if percent < 50}<Volume1 size={19} />{:else}<Volume2
        size={19}
      />{/if}
  </button>
  <div class="control">
    <div class="rail"><i></i></div>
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
</div>

<style>
  .volume {
    display: flex;
    align-items: center;
    position: relative;
    flex: none;
  }
  .control {
    width: var(--volume-width, 110px);
    padding: 0 13px;
    height: 36px;
    display: flex;
    align-items: center;
    position: relative;
  }
  .volume:not(.large) .control {
    position: absolute;
    right: 100%;
    border-radius: 30px;

    opacity: 0;
    transform: scaleX(0.12);
    transform-origin: right;
    pointer-events: none;
    transition:
      transform 240ms var(--ease),
      opacity 150ms var(--ease);
  }
  .volume:not(.large):is(:hover, :has(:focus-visible), :has(input:active)) .control {
    opacity: 1;
    transform: none;
    pointer-events: auto;
  }
  .volume:not(.large)::before {
    content: '';
    position: absolute;
    inset: 0;
    pointer-events: none;
    border-radius: 40px;
    background: var(--hover);
    opacity: 0;
    transition:
      left 240ms var(--ease),
      opacity 180ms ease;
  }
  .volume:not(.large):is(:hover, :has(:focus-visible), :has(input:active))::before {
    left: calc(0px - var(--volume-width, 110px));
    opacity: 1;
  }
  .volume:not(.large) .speaker:hover {
    background: transparent;
  }
  .rail {
    width: 100%;
    height: 6px;
    background: var(--rail);
    border-radius: 12px;
  }
  i {
    display: block;
    width: var(--level);
    border-radius: inherit;
    background: var(--accent);
    height: 100%;
    transition: width 85ms linear;
  }
  input {
    appearance: none;
    position: absolute;
    inset: 0 7px;
    margin: 0;
    opacity: 0;
    height: 100%;
    width: calc(100% - 14px);
    cursor: pointer;
  }
  input::-webkit-slider-thumb {
    appearance: none;
    width: 12px;
    height: 20px;
  }
  .control:has(input:active) i {
    transition: none;
  }
  .control:has(input:focus-visible) {
    box-shadow: var(--selection-glow);
  }
  .large {
    width: 100%;
    gap: 3px;
  }
  .large .control {
    flex: 1;
  }
</style>
