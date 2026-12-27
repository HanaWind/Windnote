import { readFileSync } from 'node:fs';
import vm from 'node:vm';
import { test } from 'node:test';
import assert from 'node:assert/strict';

const source = readFileSync(new URL('../src-tauri/src/qq/favorites.js', import.meta.url), 'utf8')
  .trim()
  .replace(/;+$/, '');
const row = (i) => ({
  mid: 'ID' + i,
  title: 'Song ' + i,
  singer: [{ name: 'Windnote' }],
  album: { mid: 'A', name: 'Album' },
  interval: 85,
});
function browser(respond, pathname = '/n/ryqq_v2/profile') {
  const window = {};
  window.top = window;
  const calls = [];
  const context = {
    window,
    location: { origin: 'https://y.qq.com', pathname },
    AbortSignal,
    fetch: async (raw, init) => {
      const url = new URL(raw);
      const req = JSON.parse(url.searchParams.get('data')).library;
      calls.push({
        origin: url.origin,
        path: url.pathname,
        method: req.method,
        param: req.param,
        redirect: init.redirect,
      });
      return {
        ok: true,
        headers: new Headers(),
        json: async () => ({ code: 0, library: { code: 0, data: await respond(req, calls.length) } }),
      };
    },
  };
  const run = vm.runInNewContext('(' + source + ')', context);
  async function load(command) {
    let packet = run(command);
    for (let i = 0; i < 20 && packet?.phase === 'waiting'; i++) {
      await new Promise((done) => setImmediate(done));
      packet = run({ op: 'poll' });
    }
    return JSON.parse(JSON.stringify(packet));
  }
  return { calls, load };
}
const start = { op: 'favorites', name: 'Listener', preview: ['ID0'] };

test('normal service pagination can read beyond the ten-song web preview', async () => {
  const { calls, load } = browser(({ param }) => ({
    dirinfo: {
      dirid: 201,
      owndir: 1,
      host_nick: 'Listener',
      headurl: 'https://q.qlogo.cn/example.png',
      songnum: 217,
    },
    total_song_num: 217,
    songlist: Array.from({ length: Math.min(param.song_num, 217 - param.song_begin) }, (_, i) =>
      row(i + param.song_begin),
    ),
  }));
  const all = [];
  let response = await load(start);
  do {
    assert.equal(response.phase, 'ok');
    assert.equal(response.name, 'Listener');
    assert.equal(response.total, 217);
    assert.equal(response.avatar, 'https://q.qlogo.cn/example.png');
    all.push(...response.items);
    if (!response.more) break;
    response = await load({ op: 'next' });
  } while (all.length <= 217);
  assert.equal(all.length, 217);
  assert.equal(all[216].mid, 'ID216');
  assert.deepEqual(
    calls.map((r) => r.param.song_begin),
    [0, 100, 200],
  );
  assert(
    calls.every(
      (r) =>
        r.origin === 'https://u.y.qq.com' &&
        r.path === '/cgi-bin/musicu.fcg' &&
        r.redirect === 'error' &&
        r.method === 'CgiGetDiss' &&
        r.param.dirid === 201,
    ),
  );
});

test('account-specific selectors stay in the provider and unrecognized content is discarded', async () => {
  const { load, calls } = browser(({ param }, n) => {
    if (n === 1) return null;
    if (n === 2)
      return {
        login_uin: 874574,
        encrypt_login: 'privateExample',
        dirinfo: { host_nick: 'Listener', owndir: 1 },
      };
    if (param.enc_host_uin === 'privateExample')
      return {
        dirinfo: { dirid: 201 },
        songlist: [{ ...row(0), privateInfo: 'unwanted' }],
        total_song_num: 1,
      };
    return null;
  });
  const result = await load({ ...start, created: '20122' });
  assert.equal(result.phase, 'ok');
  assert.equal(calls.length, 3);
  assert.doesNotMatch(JSON.stringify(result), /privateExample|874574|unwanted/);
  const other = browser(() => ({ dirinfo: { dirid: 201 }, songlist: [row(51)] }));
  assert.equal((await other.load(start)).phase, 'unavailable');
  const missing = browser(() => null, '/n/ryqq_v2/search');
  assert.equal(await missing.load(start), null);
  assert.equal(missing.calls.length, 0);
  const broken = browser(() => {
    throw new Error('Offline');
  });
  assert.equal((await broken.load(start)).phase, 'unavailable');
});

test('the account adapter requests only metadata and does not export session data', () => {
  assert.doesNotMatch(
    source,
    /document\.cookie|localStorage|sessionStorage|__TAURI|\.currentSrc\b|XMLHttpRequest|vkey|play_url/i,
  );
  assert.deepEqual(
    [...source.matchAll(/https:\/\/([\w.-]+)/g)].map((m) => m[1]),
    ['y.qq.com', 'u.y.qq.com'],
  );
});
test('membership and list enrichment are scoped to the signed-in profile, independent of favorite pagination', async () => {
  for (const [reply, tier] of [
    [{ svip: 1, identity: { vip: 1 } }, 'super'],
    [{ svip: 0, identity: { vip: 1 } }, 'green'],
    [{ svip: 0, identity: { vip: 0 } }, 'regular'],
    [{ svip: 0, identity: {} }, 'unknown'],
    [{ vip: 1 }, 'unknown'],
    [null, 'unknown'],
  ]) {
    const { calls, load } = browser(async ({ method }) => {
      if (method === 'vip_login_base') return reply;
      if (method === 'GetPlaylistByUin')
        return {
          v_playlist: [{ tid: '123', desc: 'test<br/>detail', logo: 'https://qpic.y.qq.com/sample' }],
        };
      return {
        login_uin: 13579,
        dirinfo: { dirid: 201, owndir: 1, songnum: 1 },
        songlist: [{ ...row(0), pay: { pay_play: 1, pay_down: 0 } }],
      };
    });
    const packet = await load({ ...start, profile: true });
    assert.equal(packet.membership, tier);
    assert.deepEqual(packet.artwork, [
      { mid: '123', description: 'test detail', cover: 'https://qpic.y.qq.com/sample' },
    ]);
    assert.equal(packet.items.length, 1);
    assert.equal(packet.items[0].vip, true);
    assert.equal(packet.items[0].vipDownload, false);
    assert(!JSON.stringify(packet).includes('13579'));
    assert.equal(calls.filter((x) => x.method === 'vip_login_base').length, 1);
  }
});
