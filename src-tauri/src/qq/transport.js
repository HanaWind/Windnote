// The built-in QQ player owns the stream and its entitlement checks. This
// adapter operates controls only and reports observed state, never media URLs.
(request) => {
  if (window.top !== window || location.origin !== 'https://y.qq.com') return null;
  const one = (s) => document.querySelector(s);
  const all = (s) => Array.from(document.querySelectorAll(s));
  const text = (n) => n?.textContent?.trim() || '';
  const exposed = (el) =>
    el.getClientRects().length > 0 &&
    getComputedStyle(el).visibility !== 'hidden' &&
    !el.closest?.('[hidden],[aria-hidden=true]');
  const click = (el) => {
    if (el) {
      el.click();
      return true;
    }
    return false;
  };
  // A slow image should not hold up controls already mounted by the site.
  const state = { ready: document.readyState !== 'loading', login: all('.login-box').some(exposed) };
  if (request.op === 'start') {
    const play = all('.mod_btn_green,.data__actions a,.data__actions button').find(
      (el) => text(el) === '播放' && exposed(el) && !el.matches('[disabled],[aria-disabled=true],.disabled'),
    );
    const recording = location.pathname.match(/^\/n\/ryqq(?:_v2)?\/songDetail\/([a-zA-Z0-9]+)\/?$/);
    if (state.ready && play && !state.login && recording && recording[1] === request.mid) {
      state.started = click(play);
    }
    return state;
  }
  if (request.op === 'landing') {
    state.failed = all('.yqq-dialog-content:not(:has(.login-box)),.mod_popup:not(:has(.login-box))').some(
      exposed,
    );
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
  const times =
    Number.isFinite(audio?.duration) && Number.isFinite(audio?.currentTime)
      ? []
      : text(one('.player_music__time')).match(/\d{1,3}:\d{2}(?::\d{2})?/g) || [];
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
  const startupGain = Symbol.for('windnote.startupGain');
  if (request.op === 'volume') {
    if (audio) {
      audio.volume = request.value;
      if (typeof document[startupGain] === 'function') document[startupGain](audio);
    } else drive('.player_voice .player_progress__inner', request.value);
  }
  if (request.op === 'seek' && duration > 0) {
    const target = Math.min(request.value, duration);
    if (audio) audio.currentTime = target;
    else drive('.player_progress:not(.player_voice) .player_progress__inner', target / duration);
  }
  const status = {
    ...state,
    gainPending: !!audio && typeof document[startupGain] === 'function',
    mid,
    playing: active(),
    ended: !!audio?.ended,
    position,
    duration,
    failed:
      !!audio?.error ||
      all('.yqq-dialog-content:not(:has(.login-box)),.mod_popup:not(:has(.login-box))').some(exposed),
  };
  // The steady-state clock reads no quality menu, costly layout or option list.
  if (['tick', 'toggle', 'volume', 'seek'].includes(request.op)) return status;
  if (request.mid && request.mid !== mid)
    return { ...status, listed: false, canInspect: false, selected: false, options: [] };
  const label = (el) => [text(el), el?.label, el?.title, el?.getAttribute?.('aria-label')].join(' ');
  const belongsToSong = (el, target) => {
    const selector = '[data-song-mid],[data-songmid],[data-mid]';
    for (const node of [el, el.parentElement?.closest(selector)]) {
      const data = node?.dataset;
      for (const id of [data?.songMid, data?.songmid, data?.mid]) {
        if (id != null && (!target || id !== target)) return false;
      }
    }
    return true;
  };
  // A native radio can be visually hidden behind its associated label.
  // Keep the input as the source of selection state. Only use its unique
  // visible label when it belongs to this song and this particular picker.
  const labels = new Map();
  const hostFor = (el, menu) => {
    if (el.tagName !== 'INPUT' || el.type !== 'radio' || !el.labels?.length) return el;
    const linked = Array.from(el.labels).filter(exposed);
    const [host] = linked;
    if (
      linked.length !== 1 ||
      host.control !== el ||
      (menu && !menu.contains(host)) ||
      !belongsToSong(host, mid) ||
      blocked(host) ||
      host.closest?.('[class*="download"],[data-download-quality],[download]') ||
      el.closest?.('[hidden],[aria-hidden=true]') ||
      host.querySelector?.('button,a[href],[role=button]')
    )
      return null;
    labels.set(el, host);
    return host;
  };
  const qualityOf = (el) => {
    if (!el) return null;
    const host = labels.get(el);
    const t = host ? label(el) + ' ' + label(host) : label(el);
    if (/臻品|母带|Hi[- ]?Res|全景声|沉浸|杜比/i.test(t)) return null;
    // A wrapper may contain several options. Require a single consistent grade
    // across visible labels and explicit public control attributes.
    const grades = new Set();
    if (/无损|\bSQ\b|\bFLAC\b/i.test(t)) grades.add('sq');
    if (/高品(?:质)?(?=$|\s|[（(])|高音质|高质(?=$|\s|[（(])|\bHQ\b|\b320\s*k(?:bps|bit\/s|b\/s)?\b/i.test(t))
      grades.add('hq');
    if (/标准|普通|\b128\s*k(?:bps|bit\/s|b\/s)?\b/i.test(t)) grades.add('standard');
    const data = el.dataset || {};
    for (const value of [
      data.quality,
      data.bitrate,
      data.bitRate,
      host?.dataset?.quality,
      host?.dataset?.bitrate,
      host?.dataset?.bitRate,
      (el.tagName === 'OPTION' || (el.tagName === 'INPUT' && el.type === 'radio')) &&
      /^(?:standard|hq|sq|lossless|flac|128|320|128000|320000)$/i.test(el.value)
        ? el.value
        : undefined,
    ]) {
      if (value == null || value === '') continue;
      const token = String(value).trim().toLowerCase();
      if (/^(?:sq|flac|lossless)$/.test(token)) grades.add('sq');
      else if (/^(?:hq|320(?:\s*k(?:bps|bit\/s|b\/s)?)?|320000(?:\s*bps)?)$/.test(token)) grades.add('hq');
      else if (/^(?:standard|128(?:\s*k(?:bps|bit\/s|b\/s)?)?|128000(?:\s*bps)?)$/.test(token))
        grades.add('standard');
      else return null;
    }
    return grades.size === 1 ? [...grades][0] : null;
  };
  const disabled = (el) =>
    el.matches(
      ':disabled,[disabled],[aria-disabled=true],[class*=disabled],[class*=locked],[class*=unavailable],[class*=forbid]',
    ) ||
    !!el.closest?.('[inert],[data-disabled=true],[data-locked=true],[aria-disabled=true],.disabled,.locked');
  const blocked = (el) =>
    disabled(el) ||
    !!el.querySelector?.(
      'button:disabled,input:disabled,[aria-disabled=true],.lock,[class^=lock],[class*=_lock],[class*="-lock"],[title*=开通]',
    ) ||
    /开通|升级|客户端|不可用|暂不支持|购买|到期|无权限|需付费|仅限会员|试听/.test(label(el));
  const buttons = all(
    '.player_quality__btn,.btn_big_quality,.player_quality__current,.player_quality__switch,.btn_quality,.player_music__quality,button[aria-label*="音质"],[title="切换音质"],[title="音质"],[class*="quality"] [aria-haspopup],.player__ft [title*="音质"],.player__ft [data-action="quality"],[data-action="switch-quality"]',
  ).filter(exposed);
  // A popup root may contain locked entries alongside usable ones. Check
  // the trigger itself here and each option independently below.
  const triggers = buttons.filter(
    (el) =>
      !disabled(el) &&
      belongsToSong(el, mid) &&
      !el.matches('select') &&
      !el.closest?.('[class*="download"]') &&
      !/开通|购买|升级|客户端|试听/.test(
        [el.title, el.getAttribute('aria-label'), el.firstElementChild ? '' : text(el)].join(' '),
      ),
  );
  const qualityButton =
    triggers.find((el) => el.matches('button,a,[role=button],[aria-haspopup]')) || triggers[0];
  if (qualityButton && !state.login && request.op === 'hoverQuality') {
    for (const type of ['mouseover', 'mouseenter'])
      qualityButton.dispatchEvent(new MouseEvent(type, { bubbles: type === 'mouseover' }));
  }
  const selector =
    '.player_quality__item,.quality_list__item,.mod_quality .quality__item,[class*="quality"] [role=option],[class*="quality"] [role=menuitem],[class*="quality"] [role=menuitemradio],[class*="quality"] [role=radio],[class*="quality"] input[type=radio],.player__ft input[type=radio][name="quality"],[class*="quality"] li,[class*="quality"] [data-quality],[class*="quality"] [data-bitrate],.player_quality__list button,.quality_list a';
  const popupId = () =>
    qualityButton?.getAttribute('aria-controls') || qualityButton?.getAttribute('aria-owns');
  const entriesForPlayer = () => {
    // Menus rendered in a portal are linked by the player's own aria-controls.
    const id = popupId();
    const menu = id && document.getElementById(id);
    if (id && (!menu || !belongsToSong(menu, mid))) return [];
    const entries = menu
      ? menu.querySelectorAll(
          selector +
            ',[role=option],[role=menuitem],[role=menuitemradio],[role=radio],input[type=radio],button,[data-quality],[data-bitrate]',
        )
      : all(selector);
    return Array.from(entries).filter(
      (el) =>
        !el.matches('select,option,label') &&
        !el.querySelector?.('input[type=radio]') &&
        !!hostFor(el, menu) &&
        exposed(labels.get(el) || el) &&
        belongsToSong(el, mid) &&
        !el.closest?.('[class*="download"],[data-download-quality],[download]'),
    );
  };
  let entries = entriesForPlayer();
  if (
    qualityButton &&
    !state.login &&
    ((request.op === 'quality' &&
      qualityOf(qualityButton) !== request.quality &&
      qualityButton.getAttribute('aria-expanded') !== 'true') ||
      (request.op === 'inspect' && !entries.length && qualityButton.getAttribute('aria-expanded') !== 'true'))
  ) {
    click(qualityButton);
    entries = entriesForPlayer();
  }
  // Native dropdown options have no layout box until the browser opens the
  // picker. Require a visible, enabled *player* control and a matching song.
  const native = new Map();
  if (mid && !state.login && !entries.length) {
    const id = popupId();
    const menu = id && document.getElementById(id);
    const pickers = id
      ? menu && belongsToSong(menu, mid)
        ? menu.matches?.('select')
          ? [menu]
          : menu.querySelectorAll('select')
        : []
      : all(
          'select.player_quality,select[aria-label="音质"],.player__ft select[data-action="quality"],.player_quality__list select',
        );
    for (const control of pickers) {
      if (
        !control.options ||
        !exposed(control) ||
        disabled(control) ||
        control.multiple ||
        !belongsToSong(control, mid) ||
        control.closest('[class*="download"]')
      )
        continue;
      for (const option of control.options) {
        if (
          option.hidden ||
          option.closest('[hidden],optgroup:disabled,[aria-hidden=true]') ||
          !belongsToSong(option, mid) ||
          blocked(option) ||
          !qualityOf(option)
        )
          continue;
        native.set(option, control);
      }
    }
    if (new Set(native.values()).size === 1) entries = [...native.keys()];
    else native.clear();
  }
  const options = state.login ? [] : entries.filter((el) => !blocked(el) && qualityOf(el));
  const chosen = entries.find(
    (o) =>
      o.matches(':checked,[aria-selected=true],[aria-checked=true],.current,.selected,[class*=--current]') &&
      !blocked(o),
  );
  if (request.op === 'selectQuality' && !state.login) {
    const option = options.find((o) => qualityOf(o) === request.quality);
    const picker = native.get(option);
    if (picker) {
      picker.selectedIndex = option.index;
      picker.dispatchEvent(new Event('input', { bubbles: true }));
      picker.dispatchEvent(new Event('change', { bubbles: true }));
      status.selected = true;
    } else status.selected = click(labels.get(option) || option);
  }
  return {
    ...status,
    actual: qualityOf(chosen) || qualityOf(qualityButton),
    listed: entries.length > 0,
    canInspect: !!qualityButton && !state.login,
    options: [...new Set(options.map(qualityOf))],
  };
};
