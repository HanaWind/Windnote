import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';

// Exercise the same adapter expressions that Rust runs in a provider view.
// These fixtures contain neither an account nor a network or audio source.
function adapter(script, path, selectors = {}, options = {}) {
  const source = readFileSync(new URL('../src-tauri/src/qq/' + script + '.js', import.meta.url), 'utf8');
  const window = {};
  window.top = options.child ? {} : window;
  const document = {
    readyState: options.readyState || 'complete',
    getElementById(id) {
      return options.popups?.[id] || null;
    },
    querySelectorAll(selector) {
      return Object.entries(selectors)
        .filter(([key]) => selector.split(',').includes(key))
        .flatMap(([, nodes]) => nodes);
    },
    querySelector(selector) {
      return this.querySelectorAll(selector)[0] || null;
    },
  };
  // Match the invocation in qq/session.rs, including the semicolon handling.
  const fn = vm.runInNewContext('(' + source.trim().replace(/;+$/, '') + ')', {
    window,
    document,
    Event,
    location: new URL(path, options.origin || 'https://y.qq.com'),
    getComputedStyle: () => ({ visibility: 'visible' }),
  });
  return (request) => JSON.parse(JSON.stringify(fn(request)));
}

function button(label, disabled = false) {
  return {
    textContent: label,
    clicks: 0,
    dataset: {},
    className: '',
    getClientRects: () => [{}],
    closest: () => null,
    querySelector: () => null,
    getAttribute: () => null,
    matches: () => disabled,
    click() {
      this.clicks++;
    },
  };
}

test('the login adapter requests a dialog only once and never accepts a guest as the profile', () => {
  const guest = button('登录');
  const panel = adapter('panel', '/n/ryqq_v2/profile', {
    '.top_login__link:not([class*=avatar])': guest,
    '.profile__name': button('Loading'),
  });
  assert.equal(panel({ op: 'account' }).signedIn, false);
  assert.equal(panel({ op: 'login' }).guest, true);
  panel({ op: 'login' });
  assert.equal(guest.clicks, 1);
  const profile = adapter('panel', '/n/ryqq_v2/profile', {
    '.profile__name': button('Listener'),
  })({ op: 'account' });
  assert.equal(profile.name, 'Listener');
  assert.equal(profile.inProfile && profile.signedIn, true);
});

test('a signed-in profile wins over stale header links and sign-out is never clicked', () => {
  const signOut = button('退出登录');
  const stale = button('登录');
  const profile = adapter('panel', '/n/ryqq_v2/profile', {
    '.top_login__link:not([class*=avatar])': [stale, signOut],
    '.mod_tab__item': button('我喜欢'),
    '.profile__name': button('Listener'),
  });
  assert.equal(profile({ op: 'login' }).signedIn, true);
  assert.equal(profile({ op: 'read', kind: 'song' }).guest, false);
  const user = adapter('panel', '/n/ryqq_v2/profile', {
    '.top_login__link:not([class*=avatar])': signOut,
    '.top_login__cover': button(''),
  });
  assert.equal(user({ op: 'login' }).signedIn, true);
  assert.deepEqual([signOut.clicks, stale.clicks], [0, 0]);
});

test('account tabs tolerate counts, disabled pagination is never clicked', () => {
  const mine = button('我创建的歌单（ 12 ）');
  const saved = button('收藏的歌单 4');
  const next = button('下一页', true);
  const panel = adapter('panel', '/n/ryqq_v2/profile', {
    '.mod_tab a': [mine, saved],
    '.mod_page_nav .next': next,
  });
  assert(panel({ op: 'tab', key: 'created' }));
  assert(panel({ op: 'tab', key: 'collected' }));
  assert.equal(panel({ op: 'next' }), false);
  assert.deepEqual([mine.clicks, saved.clicks, next.clicks], [1, 1, 0]);
});

test('only the requested song page can start the native provider player', () => {
  const play = button('播放');
  const selectors = { '.mod_btn_green': play };
  const path = '/n/ryqq_v2/songDetail/m1';
  const start = { op: 'start', mid: 'm1' };
  assert.equal(adapter('transport', path, selectors, { child: true })(start), null);
  assert.equal(adapter('transport', path, selectors, { origin: 'https://example.test' })(start), null);
  assert.equal(adapter('transport', path, { ...selectors, '.login-box': button('登录') })(start).login, true);
  assert.equal(adapter('transport', path, selectors)({ ...start, mid: 'm12' }).started, undefined);
  assert.equal(play.clicks, 0);
  assert.equal(adapter('transport', path, selectors)(start).started, true);
  assert.equal(play.clicks, 1);
});

test('mounted playback controls work before page images finish loading, but only for matching song pages', () => {
  const play = button('播放');
  const options = { readyState: 'interactive' };
  const selectors = { '.mod_btn_green': [button('播放', true), play] };
  const req = { op: 'start', mid: 'S1' };
  assert(!adapter('transport', '/n/ryqq_v2/albumDetail/S1', selectors, options)(req).started);
  assert(adapter('transport', '/n/ryqq_v2/songDetail/S1', selectors, options)(req).started);
  assert.equal(play.clicks, 1);
});

function startupFixture(path = '/n/ryqq_v2/player', child = false) {
  const handlers = new Map();
  const target = {
    addEventListener: (type, fn) => handlers.set(type, fn),
    removeEventListener: (type) => handlers.delete(type),
  };
  class HTMLAudioElement {
    volume = 0.62;
    muted = true;
  }
  const audio = new HTMLAudioElement();
  const window = { ...target };
  window.top = child ? {} : window;
  let timeout;
  const origin = 'https://y.qq.com';
  const context = vm.createContext({
    window,
    document: {
      ...target,
      querySelector: (selector) => (selector === 'audio' ? audio : null),
      querySelectorAll: () => [],
    },
    location: new URL(path, origin),
    HTMLAudioElement,
    setTimeout: (fn) => (timeout = fn),
    clearTimeout: () => (timeout = undefined),
  });
  const script = (name) => {
    const source = readFileSync(new URL('../src-tauri/src/qq/' + name + '.js', import.meta.url), 'utf8');
    return vm.runInContext('(' + source.trim().replace(/;+$/, '') + ')', context);
  };
  const prime = () => script('startup-gain')(origin);
  prime();
  return { audio, handlers, prime, transport: script('transport'), expire: () => timeout?.() };
}

test('startup holds only the player audio until the first volume, without changing mute or later resumes', () => {
  const { audio, handlers, prime, transport, expire } = startupFixture();
  const other = new audio.constructor();
  handlers.get('loadstart')({ target: other });
  assert.equal(other.volume, 0.62);
  handlers.get('play')({ target: audio });
  assert.equal(audio.volume, 0);
  assert.equal(transport({ op: 'tick' }).gainPending, true);
  assert.equal(transport({ op: 'volume', value: 0 }).gainPending, false);
  expire();
  assert.equal(audio.volume, 0);
  prime();
  assert.equal(handlers.size, 0);
  transport({ op: 'volume', value: 0.43 });
  assert.equal(audio.volume, 0.43);
  assert.equal(audio.muted, true);
});

test('a fresh player document releases gain on a failed handoff and ignores unrelated pages', () => {
  const { audio, handlers, expire } = startupFixture('/n/ryqq/player/');
  handlers.get('playing')({ target: audio });
  assert.equal(audio.volume, 0);
  expire();
  assert.equal(audio.volume, 0.62);
  assert.equal(handlers.size, 0);
  assert.equal(startupFixture('/n/ryqq_v2/songDetail/S1').handlers.size, 0);
  assert.equal(startupFixture('/n/ryqq/player', true).handlers.size, 0);
  assert.equal(startupFixture('https://example.test/n/ryqq/player').handlers.size, 0);
});

test('steady-state progress polling never scans quality menus or reads lyric nodes', () => {
  const forbidden = {
    getClientRects() {
      throw Error('measured a quality option');
    },
    get textContent() {
      throw Error('read a lyric');
    },
  };
  const tick = adapter('transport', '/n/ryqq/player', {
    audio: { paused: false, ended: false, duration: 160, currentTime: 39.125 },
    '.player_music__info a[href*="/songDetail/"]': { pathname: '/n/ryqq/songDetail/M' },
    '.quality_list__item': forbidden,
    '.song_info__lyric_inner p': forbidden,
  })({ op: 'tick' });
  assert.equal(tick.playing, true);
  assert.equal(tick.mid, 'M');
  assert.equal(tick.position, 39.125);
  assert.equal(tick.duration, 160);
  assert(!('options' in tick));
});

test('player supports linked menus and provider tags without enabling restricted qualities', () => {
  const toggle = { ...button('标准'), getAttribute: (k) => (k === 'aria-controls' ? 'audio-menu' : null) };
  const option = { ...button('高'), dataset: { quality: 'HQ' } };
  const locked = { ...button('SQ'), title: '仅客户端' };
  const selectors = { '.btn_big_quality': toggle };
  const options = { popups: { 'audio-menu': { querySelectorAll: () => [option, locked] } } };
  const player = adapter('transport', '/n/ryqq/player', selectors, options);
  assert.deepEqual(player({ op: 'inspect' }).options, ['hq']);
  assert(player({ op: 'selectQuality', quality: 'hq' }).selected);
  assert(!player({ op: 'selectQuality', quality: 'sq' }).selected);
  const signedOut = adapter(
    'transport',
    '/n/ryqq/player',
    { ...selectors, '.login-box': button('登录') },
    options,
  );
  assert.deepEqual(signedOut({ op: 'inspect' }).options, []);
  assert.deepEqual([toggle.clicks, option.clicks, locked.clicks], [0, 1, 0]);
});

test('linked export menus are checked again for the correct recording before submit', () => {
  const toggle = {
    ...button('下载歌曲'),
    getAttribute: (k) => (k === 'aria-controls' ? 'download-menu' : null),
  };
  const option = { ...button('保存'), dataset: { downloadQuality: 'hq' } };
  const locked = button('臻品无损 SQ');
  const selectors = { '.mod_btn_download': toggle };
  const options = { popups: { 'download-menu': { querySelectorAll: () => [option, locked] } } };
  const view = adapter('download', '/n/ryqq/songDetail/Example', selectors, options);
  assert.deepEqual(view({ op: 'open', mid: 'Example' }).options, ['hq']);
  assert.equal(view({ op: 'save', mid: 'Other', quality: 'hq' }), null);
  option.matches = () => true;
  assert(!view({ op: 'save', mid: 'Example', quality: 'hq' }).submitted);
  assert.deepEqual([toggle.clicks, option.clicks, locked.clicks], [0, 0, 0]);
});

test('quality reporting comes only from available player controls', () => {
  const player = '/n/ryqq_v2/player';
  const effects = button('音效');
  const noQuality = adapter('transport', player, { '.btn_big_effect': effects });
  assert.equal(noQuality({ op: 'quality', quality: 'sq' }).actual, null);
  assert.equal(effects.clicks, 0);
  const current = button('128 kbps');
  const high = button('高品质 HQ');
  const locked = button('无损 SQ', true);
  const unsupported = button('臻品无损');
  const view = adapter('transport', player, {
    '.btn_big_quality': current,
    '.quality_list__item': [high, locked, unsupported],
    '.player_music__time': button('01:03 / 04:59'),
  });
  const info = view({ op: 'quality', quality: 'hq' });
  assert.equal(info.actual, 'standard');
  assert.deepEqual(info.options, ['hq']);
  assert.deepEqual([info.position, info.duration], [63, 299]);
  view({ op: 'selectQuality', quality: 'sq' });
  view({ op: 'selectQuality', quality: 'hq' });
  assert.deepEqual([current.clicks, high.clicks, locked.clicks, unsupported.clicks], [1, 1, 0, 0]);
});

test('transport seeks within the current track and does not toggle an already paused player', () => {
  const toggle = button('播放');
  const audio = { paused: true, ended: false, duration: 95, currentTime: 5, volume: 1 };
  const view = adapter('transport', '/n/ryqq_v2/player', { audio, '.btn_big_play': toggle });
  view({ op: 'toggle', play: false });
  assert.equal(toggle.clicks, 0);
  view({ op: 'toggle', play: true });
  assert.equal(toggle.clicks, 1);
  view({ op: 'seek', value: 300 });
  view({ op: 'volume', value: 0.25 });
  assert.equal(audio.currentTime, 95);
  assert.equal(audio.volume, 0.25);
});

test('membership follows profile badges and ignores subscription prompts and disabled badges', () => {
  const profile = (badge) =>
    adapter('panel', '/n/ryqq_v2/profile', {
      '.profile__name': button('Fixture'),
      '.profile__tit img': { ...button(''), title: badge },
    })({ op: 'account' }).membership;
  for (const [text, expected] of [
    ['绿钻豪华版', 'green'],
    ['超级会员', 'super'],
    ['普通用户', 'regular'],
    ['开通绿钻', 'unknown'],
    ['超级会员已过期', 'unknown'],
    ['', 'unknown'],
  ]) {
    assert.equal(profile(text), expected);
  }
});

test('current lyrics accept timestamps in milliseconds, reject other songs and support cursor-only updates', () => {
  const timeLine = (label, at, isActive = false) => ({
    ...button(label),
    getAttribute: (key) => (key === 'data-time' ? at : null),
    matches: () => isActive,
  });
  const lines = [timeLine('a', '0'), timeLine('b', '2500', true), timeLine('c', '4100')];
  const player = adapter('transport', '/n/ryqq_v2/player', {
    '.player_music__info a[href*="/songDetail/"]': { pathname: '/n/ryqq_v2/songDetail/Example' },
    '.player_music__time': button('00:03 / 01:30'),
    '.song_info__lyric_inner p': lines,
  });
  const query = { op: 'lyrics', mid: 'Example' };
  assert.equal(player({ ...query, mid: 'Other' }), null);
  const full = player(query);
  assert.equal(full.active, 1);
  assert.deepEqual(
    full.lines.map((l) => l.time),
    [0, 2.5, 4.1],
  );
  assert.deepEqual(player({ ...query, cursorOnly: true }), { count: 3, active: 1, lines: [] });
  lines[2] = timeLine('c', null);
  assert.deepEqual(
    player(query).lines.map((l) => l.time),
    [null, null, null],
  );
});
test('hidden and paywalled quality controls cannot be selected', () => {
  const locked = { ...button('HQ'), title: '需付费' };
  const hidden = { ...button('SQ'), getClientRects: () => [] };
  const wrapper = { ...button('SQ'), querySelector: (s) => (s.includes('button:disabled') ? {} : null) };
  const player = adapter('transport', '/n/ryqq/player', {
    '.quality_list__item': [hidden, locked, wrapper, button('标准')],
  });
  assert.deepEqual(player({ op: 'inspect' }).options, ['standard']);
  assert(!player({ op: 'selectQuality', quality: 'hq' }).selected);
  assert(!player({ op: 'selectQuality', quality: 'sq' }).selected);
  assert.equal(locked.clicks + hidden.clicks + wrapper.clicks, 0);
});
test('download actions are bound to one song and enabled web options, never client promos or playback controls', () => {
  const path = '/n/ryqq_v2/songDetail/Test';
  const safe = button('标准 128 kbps'),
    lock = button('无损 SQ', true),
    upsell = button('HQ 需开通'),
    client = button('下载客户端');
  const selectors = {
    '.mod_btn_download': client,
    '.download_quality__item': [safe, lock, upsell],
    '.quality_list__item': button('HQ'),
  };
  const offer = adapter('download', path, selectors);
  const clientOnly = adapter('download', path, { '.mod_btn_download': client });
  assert.equal(clientOnly({ op: 'open', mid: 'Test' }).clientOnly, true);
  assert.equal(offer({ op: 'open', mid: 'Other' }), null);
  assert.deepEqual(offer({ op: 'open', mid: 'Test' }).options, ['standard']);
  assert(!offer({ op: 'save', mid: 'Test', quality: 'sq' }).submitted);
  assert(offer({ op: 'save', mid: 'Test', quality: 'standard' }).submitted);
  const loggedOut = adapter('download', path, { ...selectors, '.login-box': button('登录') });
  assert.deepEqual(loggedOut({ op: 'open', mid: 'Test' }).options, []);
  assert(!loggedOut({ op: 'save', mid: 'Test', quality: 'standard' }).submitted);
  assert.equal(adapter('download', path, selectors, { child: true })({ op: 'open', mid: 'Test' }), null);
  assert.deepEqual([safe.clicks, lock.clicks, upsell.clicks, client.clicks], [1, 0, 0, 0]);
});

test('a locked child in a hover menu does not disable its parent or unlock the child', () => {
  const root = {
    ...button('音质 标准 开通无损'),
    firstElementChild: {},
    querySelector: () => button('开通无损', true),
  };
  const view = adapter('transport', '/n/ryqq_v2/player', {
    '.player_music__quality': root,
    '.player_quality__item': [button('标准'), button('开通无损', true)],
  });
  const state = view({ op: 'inspect' });
  assert.equal(state.canInspect, true);
  assert.equal(state.actual, null);
  assert.deepEqual(state.options, ['standard']);
  assert.equal(view({ op: 'selectQuality', quality: 'sq' }).selected, false);
});

for (const script of ['transport', 'download']) {
  const player = script === 'transport';
  const path = player ? '/n/ryqq/player' : '/n/ryqq/songDetail/Test';
  const open = { op: player ? 'inspect' : 'open', mid: 'Test' };
  const choose = { op: player ? 'selectQuality' : 'save', mid: 'Test' };
  const radio = player ? '[class*="quality"] [role=radio]' : '.mod_download [role=radio]';
  const current = { pathname: '/n/ryqq/songDetail/Test' };
  const song = { '.player_music__info a[href*="/songDetail/"]': current };

  test(
    script + ' reads native radio labels and rechecks ownership and entitlement at the time of use',
    () => {
      const input = {
        ...button(''),
        tagName: 'INPUT',
        type: 'radio',
        value: '320000',
        checked: false,
        matches(selector) {
          return selector.includes('input[type=radio]') || (this.checked && selector.includes(':checked'));
        },
        getClientRects: () => [],
      };
      const host = {
        ...button('高品质'),
        control: input,
        click() {
          this.clicks++;
          input.checked = true;
        },
      };
      input.labels = [host];
      const key = player ? '[class*="quality"] input[type=radio]' : '.mod_download input[type=radio]';
      const view = adapter(script, path, { ...song, [key]: input });
      assert.deepEqual(view(open).options, ['hq']);
      const reply = view({ ...choose, quality: 'hq' });
      assert.equal(player ? reply.selected : reply.needsConfirmation, true);
      if (player) assert.equal(view(open).actual, 'hq');
      for (const bad of [
        { textContent: '开通会员 HQ' },
        { dataset: { songMid: 'Other' } },
        { getClientRects: () => [] },
        { control: null },
        { dataset: { quality: 'sq' } },
        { matches: () => true },
      ]) {
        input.labels = [{ ...host, ...bad, click: () => assert.fail('invalid label') }];
        assert.deepEqual(view(open).options, []);
        view({ ...choose, quality: 'hq' });
      }
      input.labels = [host, host];
      assert.deepEqual(view(open).options, []);
      assert.equal(input.clicks, 0);
      assert.equal(host.clicks, 1);
    },
  );

  test(script + ' recognizes exact bitrates and FLAC on enabled radio choices', () => {
    const rows = [
      { ...button(''), dataset: { bitrate: '128000' } },
      { ...button(''), dataset: { quality: '320' } },
      { ...button(''), dataset: { quality: 'FLAC', songMid: 'Test' } },
    ];
    const view = adapter(script, path, { ...song, [radio]: rows });
    assert.deepEqual(view(open).options, ['standard', 'hq', 'sq']);
    for (const quality of ['standard', 'hq', 'sq']) view({ ...choose, quality });
    assert.deepEqual(
      rows.map((row) => row.clicks),
      [1, 1, 1],
    );
    rows[0].dataset = { quality: '128 kbps' };
    rows[1].dataset = { bitrate: '320000' };
    assert.deepEqual(view(open).options, ['standard', 'hq', 'sq']);
  });

  test(script + ' ignores conflicting, unsupported, locked, and mismatched song options', () => {
    const rows = [
      { ...button('标准 HQ') },
      { ...button('标准'), dataset: { bitrate: '320' } },
      { ...button(''), dataset: { bitrate: '3200' } },
      { ...button(''), dataset: { quality: 'flac', bitrate: '128' } },
      { ...button('无损'), dataset: { quality: 'hi-res' } },
      { ...button('', true), dataset: { quality: 'flac' } },
      { ...button('HQ'), dataset: { songmid: 'Other' } },
      { ...button('SQ'), parentElement: { closest: () => ({ dataset: { mid: 'Other' } }) } },
    ];
    const view = adapter(script, path, { ...song, [radio]: rows });
    assert.deepEqual(view(open).options, []);
    for (const quality of ['standard', 'hq', 'sq']) view({ ...choose, quality });
    assert(rows.every((row) => row.clicks === 0));
  });

  test(script + ' limits choices to the linked popup and rechecks the recording before clicking', () => {
    const trigger = {
      ...button(player ? '音质' : '下载歌曲'),
      getAttribute: (key) => (key === 'aria-controls' ? 'popup' : null),
    };
    const row = button('HQ');
    const unlinked = button('SQ');
    const popup = {
      dataset: { songMid: 'Test' },
      querySelectorAll: (selector) => (selector.includes('[role=radio]') ? [row] : []),
    };
    const controls = {
      ...song,
      [radio]: unlinked,
      [player ? '.btn_big_quality' : '.mod_btn_download']: trigger,
    };
    const view = adapter(script, path, controls, { popups: { popup } });
    assert.deepEqual(view(open).options, ['hq']);
    view({ ...choose, quality: 'sq' });
    popup.dataset.songMid = 'Other';
    view({ ...choose, quality: 'hq' });
    popup.dataset.songMid = 'Test';
    view({ ...choose, quality: 'hq', mid: 'Other' });
    assert.equal(row.clicks + unlinked.clicks, 0);
  });
}

test('native quality dropdown requires a visible enabled player and the current song', () => {
  const events = [];
  const options = ['标准', 'HQ', 'SQ'].map((text, index) => ({
    ...button(text, index === 2),
    index,
    getClientRects: () => [],
    matches: (s) => (s.includes(':checked') ? index === 0 : index === 2),
  }));
  const picker = { ...button(''), options, selectedIndex: 0, dispatchEvent: (e) => events.push(e.type) };
  const player = adapter('transport', '/n/ryqq/player', {
    '.player_music__info a[href*="/songDetail/"]': { pathname: '/n/ryqq/songDetail/Test' },
    'select.player_quality': picker,
  });
  const read = () => player({ op: 'inspect', mid: 'Test' });
  const choose = (quality) => player({ op: 'selectQuality', mid: 'Test', quality });
  assert.equal(read().actual, 'standard');
  assert.deepEqual(read().options, ['standard', 'hq']);
  assert.equal(choose('sq').selected, false);
  assert.equal(choose('hq').selected, true);
  assert.equal(picker.selectedIndex, 1);
  assert.deepEqual(events, ['input', 'change']);
  picker.dataset.mid = 'Different';
  assert.deepEqual(read().options, []);
  picker.dataset.mid = 'Test';
  picker.getClientRects = () => [];
  assert.deepEqual(read().options, []);
});

test('two-step downloads confirm only an enabled, checked grade in the same free dialog', () => {
  const path = '/n/ryqq/songDetail/Test';
  const confirm = button('确认下载');
  const box = { ...button('下载 HQ 确认下载'), querySelectorAll: () => [confirm] };
  let checked = false;
  const radio = {
    ...button('HQ'),
    matches: (s) => s.includes('[role=radio]') || (checked && s.includes(':checked')),
    closest: (s) => (s.includes('[role=dialog]') ? box : null),
  };
  const view = adapter('download', path, { '.mod_download [role=radio]': radio });
  const op = (step) => view({ op: step, mid: 'Test', quality: 'hq' });
  assert.equal(op('save').needsConfirmation, true);
  assert(!op('confirm').submitted);
  checked = true;
  box.dataset.songMid = 'Other';
  assert(!op('confirm').submitted);
  box.dataset.songMid = 'Test';
  box.textContent = '购买下载';
  assert(!op('confirm').submitted);
  box.textContent = 'HQ 确认下载';
  assert(op('confirm').submitted);
  assert.equal(radio.clicks, 1);
  assert.equal(confirm.clicks, 1);
});

for (const script of ['transport', 'download']) {
  test(script + ' honors linked native pickers, rechecks the song and rejects ambiguous grades', () => {
    const player = script === 'transport';
    const path = '/n/ryqq/' + (player ? 'player' : 'songDetail/Test');
    const events = [];
    const confirm = button('确认下载');
    const box = { ...button('选择音质'), querySelectorAll: () => [confirm] };
    const options = ['标准', '高品', '无损', 'HQ', '不可用'].map((name, index) => ({
      ...button(name, index === 4),
      index,
      tagName: 'OPTION',
      value: ['128000', '320', 'flac', 'sq', 'hq'][index],
      getClientRects: () => [],
    }));
    const picker = {
      ...button(''),
      options,
      selectedIndex: 0,
      dispatchEvent: (e) => events.push(e.type),
      closest: (selector) => (selector.includes('[role=dialog]') ? box : null),
    };
    const popup = {
      dataset: { songMid: 'Test' },
      querySelectorAll: (selector) => (selector === 'select' ? [picker] : []),
    };
    const trigger = {
      ...button(player ? '音质' : '下载'),
      getAttribute: (name) => (name === 'aria-owns' ? 'popup' : null),
    };
    const view = adapter(
      script,
      path,
      {
        '.player_music__info a[href*="/songDetail/"]': { pathname: '/n/ryqq/songDetail/Test' },
        [player ? '.btn_big_quality' : '.mod_btn_download']: trigger,
      },
      { popups: { popup } },
    );
    const op = (op) => view({ mid: 'Test', op, quality: 'hq' });
    assert.deepEqual(op('inspect').options, ['standard', 'hq', 'sq']);
    const choice = op(player ? 'selectQuality' : 'save');
    assert.equal(choice[player ? 'selected' : 'needsConfirmation'], true);
    assert.equal(picker.selectedIndex, 1);
    assert.deepEqual(events, ['input', 'change']);
    if (!player) {
      picker.selectedIndex = 0;
      assert(!op('confirm').submitted);
      picker.selectedIndex = 1;
      assert(op('confirm').submitted);
      assert.equal(confirm.clicks, 1);
    }
    options[1].hidden = true;
    assert.deepEqual(op('inspect').options, ['standard', 'sq']);
    popup.dataset.songMid = 'Other';
    assert.deepEqual(op('inspect').options, []);
  });
}
