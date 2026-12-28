<script lang="ts">
  import { ArrowDownUp, Check } from '@lucide/svelte';
  import { tick } from 'svelte';
  import { localOrders, type LocalOrder } from './models';
  import { prefs, t } from './i18n.svelte';
  import { reveal } from './motion';

  let root: HTMLDivElement;
  let trigger: HTMLButtonElement;
  let open = $state(false);
  let label = $derived(t('sortLocal') + ' · ' + t(prefs.localOrder));

  function dismiss() {
    open = false;
  }
  function outside(event: Event) {
    if (!event.composedPath().includes(root)) dismiss();
  }
  function focus(index: number) {
    root.querySelectorAll<HTMLButtonElement>('[role=menuitemradio]')[index]?.focus({ preventScroll: true });
  }
  async function toggle() {
    open = !open;
    await tick();
    if (open) focus(localOrders.indexOf(prefs.localOrder));
  }
  function select(order: LocalOrder) {
    prefs.localOrder = order;
    dismiss();
    trigger.focus({ preventScroll: true });
  }
  function navigate(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      dismiss();
      trigger.focus({ preventScroll: true });
      return;
    }
    const index = [...root.querySelectorAll('[role=menuitemradio]')].indexOf(e.target as Element);
    const count = localOrders.length;
    const next = {
      Home: 0,
      End: count - 1,
      ArrowUp: (index + count - 1) % count,
      ArrowDown: (index + 1) % count,
    }[e.key];
    if (next !== undefined) {
      e.preventDefault();
      focus(next);
    }
  }
  $effect(() => {
    if (!open) return;
    const controller = new AbortController();
    const options = { signal: controller.signal };
    window.addEventListener('pointerdown', outside, options);
    window.addEventListener('focusin', outside, options);
    window.addEventListener('blur', dismiss, options);
    window.addEventListener('keydown', navigate, { ...options, capture: true });
    return () => controller.abort();
  });
</script>

<div class="sort" bind:this={root}>
  <button
    class={['icon', { active: open }]}
    bind:this={trigger}
    title={label}
    aria-label={label}
    aria-expanded={open}
    aria-haspopup="menu"
    onclick={toggle}
  >
    <ArrowDownUp size={17} />
  </button>
  {#if open}
    <div
      class="panel"
      role="menu"
      aria-label={t('sortLocal')}
      in:reveal={{ dy: -5, duration: 200 }}
    >
      {#each localOrders as order}
        {#if order === 'newest'}<div class="divider" role="separator"></div>{/if}
        <button
          role="menuitemradio"
          aria-checked={prefs.localOrder === order}
          tabindex="-1"
          onclick={() => select(order)}
        >
          <span class="grow">{t(order)}</span>
          {#if prefs.localOrder === order}<Check size={15} />{/if}
        </button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .sort {
    position: relative;
  }
  .panel {
    display: grid;
    position: absolute;
    top: calc(100% + 7px);
    right: 0;
    z-index: 5;
    width: 168px;
    padding: 7px;
    border-radius: 20px;
    color: var(--ink);
    transform-origin: top right;
  }
  .panel:lang(en) {
    width: 208px;
  }
  .divider {
    height: 1px;
    margin: 5px 10px;
    background: var(--line);
  }
  .panel button {
    width: 100%;
    padding: 0 12px;
    gap: 16px;
    height: 36px;
    border-radius: 13px;
    text-align: left;
    font-size: 13px;
  }
  .panel button:hover {
    background: var(--hover);
  }
  .panel button[aria-checked='true'] {
    background: var(--tint);
    color: var(--accent-ink);
    font-weight: 600;
  }
  @media (max-width: 900px) {
    .panel {
      width: 150px;
      padding: 5px;
      border-radius: 17px;
    }
    .panel button {
      height: 32px;
      padding: 0 10px;
      gap: 10px;
      border-radius: 12px;
    }
    .divider {
      margin-block: 3px;
    }
  }
</style>
