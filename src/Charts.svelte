<script lang="ts">
  import { ArrowUpRight, AudioLines } from '@lucide/svelte';
  import type { Chart } from './models';
  import { t } from './i18n.svelte';
  let { current, select }: { current: Chart; select: (id: Chart) => void } = $props();
  const charts: Chart[] = ['26', '27', '62'];
</script>

<div class="charts" role="group" aria-label={t('charts')}>
  {#each charts as id, i}
    <button
      class={['chart', 'chart-' + id]}
      aria-pressed={current === id}
      aria-label={t('showChart', { title: t(('chart' + id) as 'chart26' | 'chart27' | 'chart62') })}
      style:--i={i}
      onclick={() => select(id)}
    >
      <div class="picture"></div>
      <span class="title">{t(('chart' + id) as 'chart26' | 'chart27' | 'chart62')}</span>
      <span class="circle">
        {#if current === id}<AudioLines size={17} />{:else}<ArrowUpRight size={17} />{/if}
      </span>
    </button>
  {/each}
</div>

<style>
  .charts {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: clamp(15px, 1.65vw, 22px);
    margin: 5px 4px 24px;
    flex-shrink: 0;
    container-type: inline-size;
  }
  .chart {
    min-width: 0;
    isolation: isolate;
    border-radius: 21px;
    align-items: flex-start;
    justify-content: space-between;
    padding: clamp(12px, 2cqw, 22px);
    flex-direction: column;
    height: clamp(107px, 14.4cqw, 158px);
    color: #382711;
    background: #ffdfaa;
    animation: arrive 440ms var(--spring) backwards;
    animation-delay: calc(var(--i) * 47ms);
  }
  .chart-27 {
    color: #153831;
    background: #c5dcc7;
  }
  .chart-62 {
    color: #602c26;
    background: #f3b1aa;
  }
  .picture {
    position: absolute;
    inset: 0;
    z-index: -2;
    pointer-events: none;
    background-image: url('./assets/charts.webp');
    background-size: 100% 303%;
    background-position: 50% calc(1% + var(--i) * 49%);
    transform: scale(1.018);
    transition:
      transform 0.65s var(--spring),
      filter 0.4s;
  }
  .chart:after {
    content: '';
    position: absolute;
    inset: 0;
    z-index: -1;
    box-shadow: inset 0 0 0 1px #4421100a;
    border-radius: inherit;
    background: linear-gradient(90deg, #fff6 0%, #fff0 60%);
  }
  .title {
    font-size: clamp(18px, 2.3cqw, 26px);
    font-weight: 700;
    letter-spacing: -0.02em;
    text-align: left;
    line-height: 1.16;
    max-width: 59%;
  }
  .chart[aria-pressed='true'] {
    box-shadow: var(--selection-glow);
  }
  .chart[aria-pressed='false']:not(:hover) .picture {
    filter: saturate(0.73);
  }
  .chart[aria-pressed='true'] .title {
    font-weight: 785;
  }
  .chart:focus-visible {
    outline-offset: 3px;
  }
  .chart:hover .picture {
    transform: scale(1.08);
    filter: saturate(1.06);
  }
  .chart:enabled:active {
    transform: scale(0.975);
  }
  .circle {
    display: grid;
    place-items: center;
    border-radius: 50%;
    height: 31px;
    width: 31px;
    background: rgba(255, 255, 255, 0.7);
    transition:
      transform var(--follow),
      background var(--tap);
  }
  .chart[aria-pressed='true'] .circle {
    background: var(--accent);
    color: var(--on);
    box-shadow: 0 3px 12px color-mix(in srgb, var(--accent) 40%, transparent);
  }
  .circle :global(svg) {
    stroke-width: 2;
  }
  .chart:hover .circle {
    transform: translate(2px, -2px) scale(1.05);
  }
  @keyframes arrive {
    from {
      opacity: 0;
      transform: translateY(14px) scale(0.97);
    }
    60% {
      opacity: 1;
    }
  }
  @media (max-height: 655px) {
    .chart {
      height: 94px;
      padding: 13px 16px;
      border-radius: 17px;
    }
    .title {
      font-size: 18px;
    }
    .charts {
      margin-bottom: 14px;
    }
    .circle {
      width: 27px;
      height: 27px;
    }
  }
</style>
