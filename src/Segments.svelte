<script lang="ts" generics="T extends string">
  import { t, type Key } from './i18n.svelte';
  let {
    label,
    value,
    options,
    onchange,
  }: { label: string; value: T; options: readonly (T & Key)[]; onchange: (v: T) => void } = $props();
</script>

<div
  class="segments"
  role="group"
  aria-label={label}
  style:--n={options.length}
  style:--i={Math.max(
    0,
    options.findIndex((x) => x === value),
  )}
>
  <i></i>
  {#each options as option}
    <button type="button" aria-pressed={value === option} onclick={() => onchange(option)}>
      {t(option)}
    </button>
  {/each}
</div>

<style>
  .segments {
    display: flex;
    position: relative;
    align-items: center;
    isolation: isolate;
    min-height: 38px;
    padding: 3px;
    background: var(--hover);
    border-radius: 14px;
  }
  i {
    position: absolute;
    left: 3px;
    top: 3px;
    bottom: 3px;
    width: calc((100% - 6px) / var(--n));
    background: var(--surface);
    border-radius: 11px;
    box-shadow: 0 1px 5px var(--shade);
    transform: translateX(calc(100% * var(--i)));
    transition: transform var(--follow);
  }
  button {
    padding: 0 10px;
    height: 32px;
    flex: 1 1 0;
    width: 0;
    white-space: nowrap;
    font-size: 13px;
    color: var(--muted);
    border-radius: 11px;
  }
  button[aria-pressed='true'],
  button:hover {
    font-weight: 600;
    color: var(--ink);
  }
  button[aria-pressed='false']:hover {
    background: var(--hover);
  }
</style>
