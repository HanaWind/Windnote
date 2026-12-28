// Autoplay can precede the first transport snapshot. Hold only the player
// element's gain until Windnote takes over. Never change muted or call play().
(origin) => {
  const player = () =>
    window.top === window &&
    location.origin === origin &&
    /^\/n\/ryqq(?:_v2)?\/player\/?$/.test(location.pathname);
  const key = Symbol.for('windnote.startupGain');
  if (!player() || key in document) return;
  const events = ['loadstart', 'loadedmetadata', 'play', 'playing'];
  let held, previous, timer;
  function restore() {
    if (held && held.volume === 0) held.volume = previous;
  }
  function release(owner) {
    clearTimeout(timer);
    for (const name of events) document.removeEventListener(name, hold, true);
    window.removeEventListener('pagehide', release);
    if (held !== owner) restore();
    document[key] = null;
  }
  function hold({ target }) {
    if (!player()) return release();
    if (!(target instanceof HTMLAudioElement) || target !== document.querySelector('audio')) return;
    if (target !== held) {
      restore();
      held = target;
      previous = held.volume;
      // A failed handoff must not leave the document permanently silent.
      timer ??= setTimeout(release, 3000);
    }
    held.volume = 0;
  }
  document[key] = release;
  for (const name of events) document.addEventListener(name, hold, true);
  window.addEventListener('pagehide', release);
};
