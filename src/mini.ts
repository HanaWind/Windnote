import { getCurrentWindow, LogicalSize } from '@tauri-apps/api/window';
import { still } from './motion';
import { prefs } from './i18n.svelte';

type NormalWindow = { maximized: boolean; size: LogicalSize };
let previous: NormalWindow | undefined;

const compact = new LogicalSize(460, 84);

// Only one native resize may be in flight. Slow frames skip intermediate
// sizes rather than queuing IPC calls long after the animation has ended.
async function resize(from: LogicalSize, to: LogicalSize) {
  const win = getCurrentWindow();
  const duration = still() ? 0 : prefs.motion === 'calm' ? 145 : 265;
  const start = performance.now();
  let frame = 0;
  while (duration && !document.hidden) {
    await new Promise<void>((resolve) => {
      const id = requestAnimationFrame(() => {
        clearTimeout(timer);
        resolve();
      });
      const timer = window.setTimeout(() => {
        cancelAnimationFrame(id);
        resolve();
      }, 48);
    });
    const progress = (performance.now() - start) / duration;
    if (progress >= 1) break;
    // On high-refresh displays a resize per refresh would overwhelm DWM.
    const step = Math.floor((progress * duration) / 16);
    if (step <= frame) continue;
    frame = step;
    const blend = progress * progress * (3 - 2 * progress);
    const tween = (a: number, b: number) => Math.round(a + (b - a) * blend);
    await win.setSize(new LogicalSize(tween(from.width, to.width), tween(from.height, to.height)));
  }
  await win.setSize(to);
}

async function restore(animate = true) {
  const win = getCurrentWindow();
  await win.setAlwaysOnTop(false);
  await win.setResizable(true);
  const normal = previous?.size ?? new LogicalSize(1140, 740);
  if (animate) await resize(compact, normal);
  else await win.setSize(normal);
  await win.setMinSize(new LogicalSize(780, 540));
  if (previous?.maximized) await win.toggleMaximize();
  previous = undefined;
}

// Reuse the same WebView so switching modes keeps the queue and scroll positions.
export async function setMini(on: boolean) {
  if (!on) return restore();
  const win = getCurrentWindow();
  const maximized = await win.isMaximized();
  if (maximized) await win.toggleMaximize();
  previous = { maximized, size: (await win.innerSize()).toLogical(await win.scaleFactor()) };
  try {
    await win.setMinSize(compact);
    await resize(previous.size, compact);
    await win.setResizable(false);
    await win.setAlwaysOnTop(true);
  } catch (e) {
    await restore(false);
    throw e;
  }
}
