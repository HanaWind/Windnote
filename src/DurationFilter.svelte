<script lang="ts">
  import { t, prefs } from './i18n.svelte';
  let { expanded = false }: { expanded?: boolean } = $props();
  let threshold = $state(0);
  $effect(() => {
    threshold = prefs.minSeconds;
  });
  function apply() {
    if (Number.isInteger(threshold) && threshold >= 0 && threshold <= 3600) prefs.minSeconds = threshold;
    else threshold = prefs.minSeconds;
  }
</script>

<div class={['duration-filter', { expanded }]}>
  <div class="choices" role="group" aria-label={t('minDuration')}>
    {#each expanded ? [0, 30, 60, 90] : [0, 60] as n}
      <button
        class="pill"
        aria-pressed={n === prefs.minSeconds}
        onclick={() => {
          prefs.minSeconds = n;
          threshold = n;
        }}
      >
        {n ? t('seconds', { n }) : t('noFilter')}
      </button>
    {/each}
  </div>
  <div class="number">
    {#if expanded}<span class="grow">{t('minDuration')}</span>{/if}
    <input
      class="field numbers"
      type="number"
      min="0"
      max="3600"
      step="1"
      aria-label={t('minDuration')}
      title={t('durationRange')}
      bind:value={threshold}
      onchange={apply}
      onkeydown={(e) => {
        if (e.key === 'Enter') e.currentTarget.blur();
      }}
    />
    <small>{t('seconds', { n: '' }).trim()}</small>
  </div>
  {#if expanded}<small>{t('minNote')}</small>{/if}
</div>

<style>
  .duration-filter,
  .choices,
  .number {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .expanded {
    flex-direction: column;
    align-items: stretch;
    gap: 15px;
  }
  .expanded .choices {
    flex-wrap: wrap;
  }
  .choices button {
    padding: 0 12px;
    min-height: 34px;
  }
  .expanded button {
    flex: 1;
  }
  .choices [aria-pressed='true'] {
    background: var(--tint);
    color: var(--accent-ink);
  }
  .field {
    height: 36px;
    width: 84px;
    border-radius: 12px;
    padding: 0 10px;
  }
</style>
