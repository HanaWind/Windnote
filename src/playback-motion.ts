// Long-running decorations share one sampling clock. Running each animation
// on the compositor's default timeline can keep a 180 Hz monitor drawing
// hundreds of frames a second even for a one-pixel movement of the playhead.
// Navigation, input feedback and scrolling use the normal display timeline.
export function createPlaybackClock(win: Window) {
  const active = new Map<Animation, number>();
  let timer: number | undefined;

  function frame() {
    const now = win.performance.now();
    for (const [animation, origin] of active) animation.currentTime = now - origin;
  }
  function update() {
    if (win.document.hidden || !active.size) {
      win.clearInterval(timer);
      timer = undefined;
    } else if (timer === undefined) {
      timer = win.setInterval(frame, 1000 / 30);
    }
  }

  return (...animations: Animation[]) => {
    if (!active.size) win.document.addEventListener('visibilitychange', update);
    const now = win.performance.now();
    for (const animation of animations) {
      animation.pause();
      active.set(animation, now - Number(animation.currentTime ?? 0));
    }
    update();
    return () => {
      for (const animation of animations) active.delete(animation);
      if (!active.size) win.document.removeEventListener('visibilitychange', update);
      update();
    };
  };
}

let shared: ReturnType<typeof createPlaybackClock> | undefined;
export function pace(...animations: Animation[]) {
  shared ??= createPlaybackClock(window);
  return shared(...animations);
}
