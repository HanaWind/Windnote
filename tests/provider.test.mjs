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
    readyState: 'complete',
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
  assert.equal(
    adapter('transport', path, { ...selectors, '.login-box': button('登录') })(start).login,
    true,
  );
  assert.equal(adapter('transport', path, selectors)({ ...start, mid: 'm12' }).started, undefined);
  assert.equal(play.clicks, 0);
  assert.equal(adapter('transport', path, selectors)(start).started, true);
  assert.equal(play.clicks, 1);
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
  const player = adapter('transport', '/n/ryqq/player', {
    '.quality_list__item': [hidden, locked, button('标准')],
  });
  assert.deepEqual(player({ op: 'inspect' }).options, ['standard']);
  assert(!player({ op: 'selectQuality', quality: 'hq' }).selected);
  assert(!player({ op: 'selectQuality', quality: 'sq' }).selected);
  assert.equal(locked.clicks + hidden.clicks, 0);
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
