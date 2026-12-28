<script lang="ts">
  import type { Snippet } from 'svelte';
  import { onMount } from 'svelte';
  import { X } from '@lucide/svelte';
  import { t } from './i18n.svelte';
  import { still } from './motion';
  import { scrollList } from './scroll';
  let {
    title,
    close,
    wide = false,
    children,
  }: { title: string; close: () => void; wide?: boolean; children: Snippet } = $props();
  let dialog: HTMLDialogElement;
  onMount(() => {
    dialog.showModal();
    dialog.querySelector('input')?.focus();
    return () => dialog.close();
  });
  function backdrop(e: PointerEvent) {
    if (e.target !== dialog) return;
    const b = dialog.getBoundingClientRect();
    if (e.clientX < b.left || e.clientX > b.right || e.clientY < b.top || e.clientY > b.bottom) close();
  }
  function dismiss() {
    if (still() || wide) {
      close();
      return;
    }
    const a = dialog.animate(
      [
        { opacity: 1, transform: 'scale(1)' },
        { opacity: 0, transform: 'scale(.97) translateY(6px)' },
      ],
      { duration: 105, easing: 'ease-out' },
    );
    void a.finished.then(close, () => {});
  }
</script>

<dialog
  {@attach scrollList}
  class={['panel', { wide }]}
  aria-label={title}
  bind:this={dialog}
  oncancel={(e) => {
    e.preventDefault();
    dismiss();
  }}
  onpointerdown={backdrop}
>
  <header class="flex">
    <h2 class="ellipsis grow">{title}</h2>
    <button type="button" class="icon" aria-label={t('dismiss')} onclick={dismiss}><X size={18} /></button>
  </header>
  {@render children()}
</dialog>

<style>
  dialog.panel {
    color: var(--ink);
    padding: 22px 24px 24px;
    width: 405px;
    max-width: calc(100vw - 30px);
    max-height: calc(100vh - 26px);
    overflow: auto;
    overscroll-behavior: contain;
    animation: dialog-in 340ms var(--spring);
  }
  dialog.panel.wide {
    padding: 13px 20px 14px;
    width: 752px;
    background: #fff;
    color: #211f1b;
    overflow: hidden;
    animation: appear 180ms var(--ease);
  }
  header {
    margin-bottom: 15px;
  }
  .wide header {
    margin-bottom: 3px;
  }
  .wide header button:hover {
    background: #0001;
    color: #211f1b;
  }
  dialog::backdrop {
    background: transparent;
  }
  @media (max-width: 420px), (max-height: 460px) {
    dialog.panel:not(.wide) {
      padding: 15px 17px 17px;
      border-radius: 20px;
    }
  }

  @keyframes dialog-in {
    from {
      transform: translateY(16px) scale(0.94);
      opacity: 0;
    }
    55% {
      opacity: 1;
    }
  }
</style>
