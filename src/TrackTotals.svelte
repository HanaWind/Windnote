<script lang="ts">
  import { untrack } from 'svelte';
  import { durationText } from './models';
  import { prefs, t } from './i18n.svelte';
  import { still } from './motion';

  let { count, seconds }: { count: number; seconds: number } = $props();
  let showing = $state(untrack(() => count));
  let elapsed = $state(untrack(() => seconds));
  $effect(() => {
    const end = count,
      total = seconds;
    const [from, before] = untrack(() => [showing, elapsed]);
    if (end <= from || still() || document.hidden) {
      showing = end;
      elapsed = total;
      return;
    }
    const start = performance.now();
    const length = prefs.motion === 'calm' ? 200 : 390;
    let frame = requestAnimationFrame(update);
    function update(now: number) {
      const progress = Math.min(1, Math.max(0, (now - start) / length));
      const ratio = 1 - (1 - progress) ** 3;
      showing = Math.round(from + (end - from) * ratio);
      elapsed = before + (total - before) * ratio;
      if (progress < 1) frame = requestAnimationFrame(update);
    }
    return () => cancelAnimationFrame(frame);
  });
</script>

<small class="numbers">
  {t('count', { count: showing })}{elapsed ? '  ·  ' + durationText(elapsed, prefs.language) : ''}
</small>
