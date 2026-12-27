import { getCurrentWindow, LogicalSize } from '@tauri-apps/api/window';

type NormalWindow = { maximized: boolean; size: LogicalSize };
let previous: NormalWindow | undefined;

async function restore() {
  const win = getCurrentWindow();
  await win.setAlwaysOnTop(false);
  await win.setResizable(true);
  await win.setMinSize(new LogicalSize(780, 540));
  await win.setSize(previous?.size ?? new LogicalSize(1140, 740));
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
    const size = new LogicalSize(460, 84);
    await win.setMinSize(size);
    await win.setSize(size);
    await win.setResizable(false);
    await win.setAlwaysOnTop(true);
  } catch (e) {
    await restore();
    throw e;
  }
}
