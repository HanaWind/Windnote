// Scroll events don't bubble. A single capture listener covers virtual lists,
// dialogs and the sidebar, including keyboard and native thumb scrolling.
export function scrollbars(root: HTMLElement) {
  const pending = new Map<HTMLElement, { deadline: number; timer: number }>();
  function reveal(event: Event) {
    if (!(event.target instanceof HTMLElement)) return;
    const node = event.target;
    const deadline = performance.now() + 650;
    const current = pending.get(node);
    if (current) {
      current.deadline = deadline;
      return;
    }
    if (
      !node.clientHeight ||
      node.scrollHeight <= node.clientHeight ||
      node.matches('.lyrics,.collapsed .my-lists')
    )
      return;
    node.dataset.scrollbar = 'shown';
    const entry = { deadline, timer: window.setTimeout(hide, 650) };
    pending.set(node, entry);
    function hide() {
      const delay = entry.deadline - performance.now();
      if (delay > 0 && node.isConnected) {
        entry.timer = window.setTimeout(hide, delay);
        return;
      }
      node.dataset.scrollbar = 'idle';
      pending.delete(node);
    }
  }
  root.addEventListener('scroll', reveal, { passive: true, capture: true });
  return () => {
    root.removeEventListener('scroll', reveal, true);
    for (const { timer } of pending.values()) window.clearTimeout(timer);
    pending.clear();
  };
}

// One short animation per list, even when wheel events arrive faster than frames.
// Hermite interpolation starts and finishes at rest. During a burst the next
// segment inherits the current speed rather than restarting from a standstill.
export function scrollList(node: HTMLElement, atEnd?: () => void) {
  const win = node.ownerDocument.defaultView!;
  let frame = 0,
    start = 0,
    target = 0,
    began = 0,
    duration = 0;
  let last = 0,
    sampled = 0,
    tangent = 0,
    velocity = 0;
  const reduced = win.matchMedia('(prefers-reduced-motion: reduce)');
  const cancel = () => {
    win.cancelAnimationFrame(frame);
    frame = 0;
  };
  function step(now: number) {
    if (Math.abs(node.scrollTop - last) > 1) {
      cancel();
      return;
    }
    const t = Math.max(0, Math.min(1, (now - began) / duration));
    const distance = target - start;
    const remaining = 1 - t;
    node.scrollTop = start + distance * t * t * (3 - 2 * t) + tangent * t * remaining * remaining;
    velocity = (remaining * (6 * distance * t + tangent * (1 - 3 * t))) / duration;
    sampled = now;
    last = node.scrollTop;
    frame = t < 1 ? win.requestAnimationFrame(step) : 0;
  }
  function wheel(event: WheelEvent) {
    if (
      event.defaultPrevented ||
      event.ctrlKey ||
      event.shiftKey ||
      !event.deltaY ||
      Math.abs(event.deltaX) > Math.abs(event.deltaY)
    )
      return;
    const y = node.scrollTop;
    const end = Math.max(0, node.scrollHeight - node.clientHeight);
    const delta = event.deltaY * (event.deltaMode === 1 ? 32 : event.deltaMode === 2 ? node.clientHeight : 1);
    if (delta > 0 && (y >= end - 1 || (frame && target >= end && y >= end - 12))) atEnd?.();
    const mode = node.ownerDocument.documentElement.dataset.motion;
    if (!end || reduced.matches || mode === 'off' || !event.cancelable) {
      cancel();
      return;
    }
    const continuing = frame && Math.abs(y - last) <= 1 && Math.sign(target - y) === Math.sign(delta);
    target = Math.max(0, Math.min(end, (continuing ? target : y) + delta));
    if (target === y) return cancel();
    event.preventDefault();
    const now = win.performance.now();
    // Rebase at the last painted frame. Multiple input events between paints
    // update the destination without postponing the first frame indefinitely.
    began = continuing ? Math.max(sampled, now - 32) : (sampled = now);
    start = last = y;
    const distance = Math.abs(target - start);
    const precision = event.deltaMode === 0 && Math.abs(delta) < 42;
    duration = (precision ? 110 : Math.min(310, 192 + distance * 0.24)) * (mode === 'calm' ? 0.7 : 1);
    // Limit the initial slope to avoid crossing the destination at an edge.
    tangent = continuing ? Math.sign(delta) * Math.min(3 * distance, Math.abs(velocity) * duration) : 0;
    if (!frame) frame = win.requestAnimationFrame(step);
  }
  function key(event: KeyboardEvent) {
    if (event.key === 'End' || event.key === 'PageDown' || event.key === 'ArrowDown') {
      if (node.scrollTop + node.clientHeight >= node.scrollHeight - 1) atEnd?.();
    }
    cancel();
  }
  node.addEventListener('wheel', wheel, { passive: false });
  node.addEventListener('pointerdown', cancel);
  node.addEventListener('keydown', key, true);
  return () => {
    cancel();
    node.removeEventListener('wheel', wheel);
    node.removeEventListener('pointerdown', cancel);
    node.removeEventListener('keydown', key, true);
  };
}
