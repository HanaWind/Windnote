import { prefs } from './i18n.svelte';
import { tick } from 'svelte';

let currentWave: ViewTransition | undefined;

export async function afterAppearance() {
  while (currentWave) await currentWave.finished.catch(() => {});
}

export function changeAppearance(change: () => void | Promise<void>) {
  currentWave?.skipTransition();
  if (
    still() ||
    !document.startViewTransition ||
    !CSS.supports('view-transition-name: appearance') ||
    document.hidden
  ) {
    change();
    return;
  }
  const root = document.documentElement;
  const box = document.activeElement?.getBoundingClientRect();
  const x = box ? box.left + box.width / 2 : innerWidth / 2;
  const y = box ? box.top + box.height / 2 : innerHeight / 2;
  const radius = Math.hypot(Math.max(x, innerWidth - x), Math.max(y, innerHeight - y));
  root.style.setProperty('--origin', x + 'px ' + y + 'px');
  root.style.setProperty('--radius', Math.ceil(radius + 2) + 'px');
  root.dataset.changing = '';
  const wave = document.startViewTransition(async () => {
    await change();
    await tick();
  });
  currentWave = wave;
  const finish = () => {
    if (currentWave !== wave) return;
    currentWave = undefined;
    delete root.dataset.changing;
    root.style.removeProperty('--origin');
    root.style.removeProperty('--radius');
  };
  void wave.finished.then(finish, finish);
}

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
// One monotone transform for the entire panel keeps icons and covers
// aligned when a close interrupts the opening animation.
export function panelZoom(_: Element) {
  return {
    duration: still() ? 0 : prefs.motion === 'calm' ? 150 : 230,
    easing: (t: number) => t * (2 - t),
    css: (t: number) => 'opacity:' + t + ';transform:scale(' + (0.9 + 0.1 * t) + ')',
  };
}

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
    if (!target || target.closest('[data-no-bloom], .shield, .backdrop')) return;
    const box = target.getBoundingClientRect();
    const glow = document.createElement('span');
    glow.className = 'press-glow';
    glow.style.cssText = 'left:' + (event.clientX - box.left) + 'px;top:' + (event.clientY - box.top) + 'px';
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
