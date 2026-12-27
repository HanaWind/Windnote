import { prefs } from './i18n.svelte';

export function still() {
  return prefs.motion === 'off' || window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

// A damped spring for entries. Exits have no overshoot, so a quickly
// interrupted popover settles in the direction of the next interaction.
export function spring(t: number) {
  const phase = t * 8.4;
  return t >= 1
    ? 1
    : 1 - Math.exp(-0.765 * phase) * (Math.cos(0.644 * phase) + 1.188 * Math.sin(0.644 * phase));
}
const settle = (t: number) => 1 - Math.pow(1 - t, 4);
export function reveal(
  _: Element,
  { dy = 9, dx = 0, scale = 0.985, duration = 360 } = {},
  options?: { direction: 'in' | 'out' | 'both' },
) {
  const quiet = still();
  const calm = prefs.motion === 'calm';
  const entering = options?.direction !== 'out';
  return {
    duration: quiet ? 0 : entering ? (calm ? 190 : duration) : 115,
    easing: entering && !calm ? spring : settle,
    css: (t: number) =>
      'opacity:' +
      Math.min(1, t * (entering ? 1.4 : 1)) +
      ';transform:translate3d(' +
      (1 - t) * dx +
      'px,' +
      (1 - t) * dy +
      'px,0) scale(' +
      (1 - (1 - t) * (1 - scale)) +
      ')',
  };
}

export function pressLight(node: HTMLElement) {
  function press(event: PointerEvent) {
    if (still() || prefs.motion === 'calm' || event.button !== 0) return;
    const target = (event.target as HTMLElement)?.closest?.('button:not(:disabled)') as HTMLElement | null;
    if (!target || target.closest('[data-no-bloom]')) return;
    const box = target.getBoundingClientRect();
    const glow = document.createElement('span');
    glow.className = 'press-glow';
    glow.style.cssText =
      'left:' + (event.clientX - box.left) + 'px;top:' + (event.clientY - box.top) + 'px';
    target.appendChild(glow);
    const animation = glow.animate(
      [
        { opacity: 0.18, transform: 'translate(-50%,-50%) scale(0)' },
        { opacity: 0, transform: 'translate(-50%,-50%) scale(1)' },
      ],
      { duration: 420, easing: 'ease-out' },
    );
    animation.finished.then(
      () => glow.remove(),
      () => glow.remove(),
    );
  }
  node.addEventListener('pointerdown', press);
  return () => node.removeEventListener('pointerdown', press);
}
