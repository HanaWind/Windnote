// Hint only the UI WebView. A visible idle player still needs progress events.
export function trackActivity(win: Window, hint: (idle: boolean) => void) {
  const events = new AbortController();
  const { signal } = events;
  const doc = win.document;
  let timer: number | undefined;
  let deadline = 0;
  let idle = false;
  let focused = doc.hasFocus();

  function check() {
    timer = undefined;
    if (doc.hidden) return;
    const left = deadline - win.performance.now();
    if (left > 0) timer = win.setTimeout(check, left);
    else if (!idle) {
      idle = true;
      hint(true);
    }
  }
  function activity() {
    if (doc.hidden || !focused) return;
    if (idle) {
      idle = false;
      hint(false);
    }
    // Pointer movement only moves the deadline. No IPC or timer per frame.
    deadline = win.performance.now() + 30_000;
    if (timer === undefined) timer = win.setTimeout(check, 30_000);
  }
  function focusChanged() {
    focused = doc.hasFocus();
    win.clearTimeout(timer);
    timer = undefined;
    if (doc.hidden) {
      // The native visibility handler owns both memory and playback when hidden.
      idle = false;
    } else if (focused) activity();
    else if (!idle) {
      deadline = win.performance.now() + 6_000;
      timer = win.setTimeout(check, 6_000);
    }
  }
  for (const event of ['pointermove', 'pointerdown', 'wheel', 'keydown']) {
    win.addEventListener(event, activity, { capture: true, passive: true, signal });
  }
  win.addEventListener('focus', focusChanged, { signal });
  win.addEventListener('blur', focusChanged, { signal });
  doc.addEventListener('visibilitychange', focusChanged, { signal });
  focusChanged();
  function release() {
    if (idle || doc.hidden) return;
    win.clearTimeout(timer);
    timer = undefined;
    idle = true;
    hint(true);
  }
  const dispose = () => {
    win.clearTimeout(timer);
    events.abort();
  };
  return Object.assign(dispose, { release });
}
