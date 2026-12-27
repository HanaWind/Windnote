// The built-in QQ player owns the stream and its entitlement checks. This
// adapter operates controls only and reports observed state, never media URLs.
(request) => {
  if (window.top !== window || location.origin !== 'https://y.qq.com') return null;
  const one = (s) => document.querySelector(s);
  const all = (s) => Array.from(document.querySelectorAll(s));
  const text = (n) => n?.textContent?.trim() || '';
  const click = (el) => {
    if (el) {
      el.click();
      return true;
    }
    return false;
  };
  const state = { ready: document.readyState === 'complete', login: !!one('.login-box') };
  if (request.op === 'start') {
    const play = all('.mod_btn_green,.data__actions a').find((el) => text(el) === '播放');
    if (state.ready && play && !state.login && location.pathname.split('/').includes(request.mid)) {
      state.started = click(play);
    }
    return state;
  }
  if (request.op === 'landing') {
    state.failed = !!one('.yqq-dialog-content:not(:has(.login-box)),.mod_popup:not(:has(.login-box))');
    return state;
  }
  if (!/^\/n\/ryqq(?:_v2)?\/player\/?$/.test(location.pathname)) return state;
  const audio = one('audio');
  const toggle = one('.btn_big_play');
  const active = () =>
    audio
      ? !audio.paused && !audio.ended
      : !!toggle && (toggle.className.includes('pause') || text(toggle).includes('暂停'));
  function drive(selector, fraction) {
    const track = one(selector);
    if (!track) return;
    const r = track.getBoundingClientRect();
    const data = {
      bubbles: true,
      cancelable: true,
      clientX: r.x + r.width * fraction,
      clientY: r.y + r.height / 2,
      button: 0,
    };
    for (const type of ['mousedown', 'mouseup', 'click']) track.dispatchEvent(new MouseEvent(type, data));
  }
  const current = one(
    '.player_music__info a[href*="/songDetail/"],.song_info__name a[href*="/songDetail/"],.songlist__item--playing a[href*="/songDetail/"]',
  );
  const mid = current?.pathname?.split('/songDetail/')[1]?.split('/')[0] || '';
  const times = text(one('.player_music__time')).match(/\d{1,3}:\d{2}(?::\d{2})?/g) || [];
  const seconds = (t) => (t ? t.split(':').reduce((s, n) => s * 60 + Number(n), 0) : 0);
  const duration = Number.isFinite(audio?.duration) ? audio.duration : seconds(times[1]);
  const position = Number.isFinite(audio?.currentTime) ? audio.currentTime : seconds(times[0]);
  if (request.op === 'lyrics') {
    if (!mid || mid !== request.mid) return null;
    // Project only the provider's rendered lyrics for the current recording.
    // Some versions expose timestamps, others only highlight the current row.
    const rows = all(
      '.song_info__lyric_inner p,.song_info__lyric p,.lyric__item,.player_lyric__line,[data-lyric-time]',
    )
      .filter((el) => text(el))
      .slice(0, 1200);
    const activeLine = rows.findIndex((el) =>
      el.matches('.on,.current,.active,[aria-current=true],[class*=item--current]'),
    );
    if (request.cursorOnly) return { active: activeLine, count: rows.length, lines: [] };
    const times = rows.map((node) => {
      const raw =
        node.getAttribute('data-time') ||
        node.getAttribute('data-lyric-time') ||
        node.getAttribute('data-start');
      if (raw == null || !/^\d+(?:\.\d+)?$/.test(raw)) return null;
      return Number(raw);
    });
    const scale = duration > 0 && times.some((t) => t > duration + 5) ? 1000 : 1;
    const timed =
      times.length > 0 &&
      times.every(
        (t, i) =>
          t !== null &&
          Number.isFinite(t) &&
          (!duration || t / scale < duration + 8) &&
          (!i || t >= times[i - 1]),
      );
    const lines = rows.map((el, i) => ({
      text: text(el).slice(0, 400),
      time: timed ? times[i] / scale : null,
    }));
    return { active: activeLine, count: rows.length, lines };
  }
  if (request.op === 'toggle' && !!request.play !== active()) click(toggle);
  if (request.op === 'volume') {
    if (audio) audio.volume = request.value;
    else drive('.player_voice .player_progress__inner', request.value);
  }
  if (request.op === 'seek' && duration > 0) {
    const target = Math.min(request.value, duration);
    if (audio) audio.currentTime = target;
    else drive('.player_progress:not(.player_voice) .player_progress__inner', target / duration);
  }
  const qualityOf = (el) => {
    const t = [text(el), el?.title, el?.getAttribute('aria-label')].join(' ');
    if (/臻品|母带|Hi[- ]?Res|全景声|沉浸|杜比/i.test(t)) return null;
    if (/无损|\bSQ\b/i.test(t)) return 'sq';
    if (/高品[质音]|高音质|\bHQ\b|320\s*k/i.test(t)) return 'hq';
    if (/标准|普通|128\s*k/i.test(t)) return 'standard';
    return null;
  };
  const qualityButton = one(
    '.player_quality__btn,.btn_big_quality,.player_quality__current,.player_quality__switch,.btn_quality,.player_music__quality,button[aria-label*="音质"],[title="切换音质"],[title="音质"],[class*="quality"] [aria-haspopup]',
  );
  const selector =
    '.player_quality__item,.quality_list__item,.mod_quality .quality__item,[class*="quality"] [role=option],[class*="quality"] [role=menuitem],[class*="quality"] li,[class*="quality"] [data-quality]';
  const blocked = (el) =>
    el.matches(
      '[disabled],[aria-disabled=true],[class*=disabled],[class*=locked],[class*=unavailable],[class*=forbid]',
    ) ||
    !!el.closest?.('[aria-disabled=true],.disabled,.locked') ||
    !!el.querySelector?.('[class*=lock],[title*=开通]') ||
    /开通|升级|仅客户端|不可用|暂不支持|购买|到期|无权限|需付费|仅限会员/.test(
      [text(el), el?.title, el?.getAttribute('aria-label')].join(' '),
    );
  const exposed = (el) => el.getClientRects().length && getComputedStyle(el).visibility !== 'hidden';
  const menuVisible = () => all(selector).some(exposed);
  if (
    qualityButton &&
    !blocked(qualityButton) &&
    ((request.op === 'quality' &&
      qualityOf(qualityButton) !== request.quality &&
      qualityButton.getAttribute('aria-expanded') !== 'true') ||
      (request.op === 'inspect' && !menuVisible()))
  ) {
    click(qualityButton);
  }
  const entries = all(selector).filter(exposed);
  const options = entries.filter((el) => !blocked(el) && qualityOf(el));
  const chosen = entries.find(
    (o) =>
      o.matches('[aria-selected=true],[aria-checked=true],.current,.selected,[class*=--current]') &&
      !blocked(o),
  );
  if (request.op === 'selectQuality' && !state.login) {
    state.selected = click(options.find((o) => qualityOf(o) === request.quality));
  }
  return {
    ...state,
    mid,
    playing: active(),
    ended: !!audio?.ended,
    position,
    duration,
    failed:
      !!audio?.error || !!one('.yqq-dialog-content:not(:has(.login-box)),.mod_popup:not(:has(.login-box))'),
    actual: qualityOf(chosen) || qualityOf(qualityButton),
    listed: entries.length > 0,
    canInspect: !!qualityButton && !blocked(qualityButton),
    options: [...new Set(options.map(qualityOf))],
  };
};
