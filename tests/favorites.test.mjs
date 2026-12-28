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
      const directory =
        url.origin === 'https://c.y.qq.com' && url.pathname === '/rsc/fcgi-bin/fcg_user_created_diss';
      const req = directory
        ? { method: 'directory', param: Object.fromEntries(url.searchParams) }
        : JSON.parse(url.searchParams.get('data')).library;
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
        json: async () =>
          directory
            ? { code: 0, data: await respond(req, calls.length) }
            : { code: 0, library: { code: 0, data: await respond(req, calls.length) } },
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

test('an opaque-only profile reads created lists by offset, separately from saved lists', async () => {
  const { calls, load } = browser(({ method, param }) => {
    if (method === 'vip_login_base') return null;
    if (method === 'CgiGetDiss')
      return {
        encrypt_login: 'opaque**',
        login_uin: 0,
        dirinfo: { dirid: 201, owndir: 1, id: 421 },
        songlist: [row(0)],
      };
    if (method === 'CgiGetPlaylistFavInfo') return { total: 1, v_list: [{ id: 843, title: 'Saved' }] };
    if (method === 'directory')
      return {
        totoal: 4,
        disslist:
          param.sin === '0'
            ? [
                { dirid: 201, tid: 421, diss_name: '我喜欢' },
                { dirid: 1, tid: 501, diss_name: 'First', diss_cover: 'https://qpic.y.qq.com/one' },
              ]
            : [
                { dirid: 2, tid: 0, id: 502, diss_name: '我喜欢' },
                { dirid: 3, tid: '10000000000000001', diss_name: 'Third' },
              ],
      };
    throw new Error(method);
  });
  await load({ ...start, profile: true });
  const details = await load({ op: 'details' });
  assert.deepEqual(details.likesIds, ['421']);
  assert.equal((await load({ op: 'saved' })).artwork[0].title, 'Saved');
  const first = await load({ op: 'created' });
  const second = await load({ op: 'created' });
  assert.equal(first.more, true);
  assert.equal(second.more, false);
  assert.deepEqual(
    [...first.artwork, ...second.artwork].map((r) => r.mid),
    ['501', '502', '10000000000000001'],
  );
  assert.equal(first.artwork[0].cover, 'https://qpic.y.qq.com/one');
  assert.equal(second.artwork[0].title, '我喜欢');
  assert.equal(second.artwork[0].directory, true);
  const reads = calls.filter((c) => c.method === 'directory');
  assert.deepEqual(
    reads.map((c) => c.param.sin),
    ['0', '2'],
  );
  assert(reads.every((c) => c.param.hostuin === 'opaque**' && c.redirect === 'error'));
  assert.doesNotMatch(JSON.stringify([details, first, second]), /opaque/);
});

test('a confirmed complete created-list response avoids a redundant directory request', async () => {
  const { load, calls } = browser(({ method }) => {
    if (method === 'CgiGetDiss')
      return { login_uin: 22213, dirinfo: { dirid: 201, owndir: 1 }, songlist: [row(0)] };
    if (method === 'GetPlaylistByUin')
      return {
        bFinish: true,
        total: 2,
        v_playlist: [
          { tid: 101, dirId: 201, dirName: 'Likes' },
          { tid: 102, dirId: 1, dirName: 'Created' },
        ],
      };
    return null;
  });
  await load({ ...start, profile: true });
  const details = await load({ op: 'details' });
  assert.deepEqual(details.likesIds, ['101']);
  assert.equal(details.artwork.length, 1);
  assert.equal(details.artwork[0].mid, '102');
  assert(!calls.some((c) => c.method === 'directory'));
});

test('profile metadata includes all created playlists and pages saved lists by the raw row count', async () => {
  const { calls, load } = browser(({ method, param }) => {
    if (method === 'vip_login_base') return null;
    if (method === 'GetPlaylistByUin')
      return {
        v_playlist: [
          { dirId: 201, tid: 123, dirName: 'Likes' },
          ...Array.from({ length: 510 }, (_, i) => ({
            dirId: i + 301,
            tid: i + 400,
            dirName: 'List ' + i,
            picUrl: 'https://qpic.y.qq.com/test',
          })),
        ],
        v_delTid: [401],
      };
    if (method === 'CgiGetPlaylistFavInfo')
      return {
        v_list: param.offset
          ? [{ tid: 7245, title: 'Saved B' }]
          : [
              { tid: 7244, title: 'Saved A' },
              { tid: 'bad', title: 'Missing' },
            ],
        total: 3,
      };
    return {
      dirinfo: { dirid: 201, owndir: 1 },
      login_uin: 13579,
      encrypt_login: 'privateExample',
      songlist: [row(0)],
    };
  });
  await load({ ...start, profile: true });
  const details = await load({ op: 'details' });
  assert.equal(details.artwork.length, 509);
  assert.equal(details.artwork[0].title, 'List 0');
  assert.equal(details.artwork[0].cover, 'https://qpic.y.qq.com/test');
  assert.equal(details.artwork.at(-1).title, 'List 509');
  const first = await load({ op: 'saved' });
  const second = await load({ op: 'saved' });
  assert.equal(first.more, true);
  assert.equal(second.more, false);
  assert.equal(first.artwork[0].saved, true);
  assert.equal(second.artwork[0].mid, '7245');
  assert.deepEqual(
    calls.filter((c) => c.method === 'CgiGetPlaylistFavInfo').map((c) => c.param.offset),
    [0, 2],
  );
  assert.doesNotMatch(JSON.stringify([first, second, details]), /privateExample|13579/);
});

test('incomplete created metadata is supplemented without losing the first result on repeated pages', async () => {
  const { load, calls } = browser(({ method }) => {
    if (method === 'CgiGetDiss')
      return { login_uin: 22213, dirinfo: { dirid: 201, owndir: 1 }, songlist: [row(0)] };
    if (method === 'GetPlaylistByUin')
      return { bFinish: false, total: 5, v_playlist: [{ tid: 902, dirId: 1, dirName: 'Created' }] };
    if (method === 'directory')
      return {
        total: 5,
        disslist: [
          { tid: 901, dirid: 201, diss_name: '我喜欢' },
          { tid: 903, dirid: 2, diss_name: 'Extra' },
        ],
      };
    return null;
  });
  await load({ ...start, profile: true });
  const first = await load({ op: 'details' });
  const extra = await load({ op: 'created' });
  const repeated = await load({ op: 'created' });
  assert.equal(first.artwork[0].mid, '902');
  assert.deepEqual(extra.likesIds, ['901']);
  assert.equal(extra.artwork[0].mid, '903');
  assert.equal(repeated.more, false);
  assert.equal(repeated.limited, true);
  assert.equal(calls.filter((c) => c.method === 'directory').length, 2);
  assert.deepEqual(calls.find((c) => c.method === 'GetPlaylistByUin').param, { uin: '22213' });
});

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
    ['y.qq.com', 'u.y.qq.com', 'c.y.qq.com'],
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
    const profile = await load({ op: 'details' });
    assert.equal(profile.membership, tier);
    assert.deepEqual(profile.artwork, [
      { mid: '123', description: 'test detail', cover: 'https://qpic.y.qq.com/sample' },
    ]);
    assert.equal(packet.items.length, 1);
    assert.equal(packet.items[0].vip, true);
    assert.equal(packet.items[0].vipDownload, false);
    assert(!JSON.stringify(packet).includes('13579'));
    assert.equal(calls.filter((x) => x.method === 'vip_login_base').length, 1);
  }
});
test('slow membership data does not block the first favorite page', async () => {
  let release;
  const slow = new Promise((resolve) => {
    release = resolve;
  });
  const { load } = browser(({ method }) =>
    method === 'vip_login_base'
      ? slow
      : {
          dirinfo: { dirid: 201, owndir: 1, songnum: 1 },
          songlist: [row(0)],
        },
  );
  const page = await load({ ...start, profile: true });
  assert.equal(page.items.length, 1);
  release({ svip: 1, identity: { vip: 1 } });
  assert.equal((await load({ op: 'details' })).membership, 'super');
});
