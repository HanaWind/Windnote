import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readFileSync } from 'node:fs';
import {
  canTransport,
  emptyPlayer,
  appendPage,
  mergedLikes,
  catalogRequest,
  durationText,
  asTrack,
  readBookmarks,
  playlistId,
} from '../src/models.ts';
import { en } from '../src/locale/en.ts';
import { zh } from '../src/locale/zh.ts';

const first = {
  id: -1,
  mid: 'aa',
  title: 'The first',
  artist: 'A',
  album: 'Collection',
  albumMid: 'a1',
  duration: 60,
};
const second = { ...first, id: -2, mid: 'bb', title: 'The second' };

test('only recognized QQ playlist links and valid, unique local bookmarks are accepted', () => {
  for (const input of [
    '123',
    'https://y.qq.com/n/ryqq_v2/playlist/123?share=1',
    'https://y.qq.com/n/ryqq/playlist/123',
    'https://i2.y.qq.com/a/playlist/123#x',
  ]) {
    assert.equal(playlistId(input), '123');
  }
  for (const input of [
    'evil/playlist/123',
    'https://y.qq.com.invalid/n/ryqq/playlist/123',
    '../123',
    '1/2',
  ]) {
    assert.equal(playlistId(input), undefined);
  }
  assert.deepEqual(readBookmarks('!'), []);
  const one = { id: '123', name: 'Test' };
  assert.deepEqual(
    readBookmarks(
      JSON.stringify([one, one, null, {}, { id: '12', name: ' ' }, { id: 'abc', name: 'Other' }]),
    ),
    [one],
  );
});

test('transport cannot start an empty, stale, or out-of-range queue', () => {
  const item = asTrack(first, false);
  for (const [index, queue] of [
    [0, []],
    [0, [-2]],
    [1, [-1]],
    [-1, [-1]],
  ]) {
    assert.equal(canTransport({ ...emptyPlayer, index, queue }, item), false);
  }
  assert.equal(canTransport({ ...emptyPlayer, queue: [-1] }), false);
  assert.equal(canTransport({ ...emptyPlayer, queue: [-1] }, item), true);
});
test('combining favorites never duplicates a saved cloud song or mutates local likes', () => {
  const local = { ...asTrack(first, true), id: 1, mid: null };
  const saved = { ...asTrack(first, true), id: 2 };
  const library = { tracks: [local, saved], playlists: [] };
  const rows = mergedLikes(library, [first, second]);
  assert.deepEqual(
    rows.map((t) => t.id),
    [-2, 1, 2],
  );
  assert(rows.every((x) => x.liked));
  assert.equal(library.tracks.length, 2);
  assert.equal(mergedLikes(library, []).length, 2);
});
test('chart and search routes stay typed, and local-only routes never issue a request', () => {
  assert.deepEqual(catalogRequest({ view: 'home', chart: '62' }), { kind: 'chart', keyword: '62' });
  assert.deepEqual(catalogRequest({ view: 'collection', kind: 'detail', mid: '92' }), {
    kind: 'detail',
    keyword: '92',
  });
  for (const view of ['likes', 'local', 'cloud', 'settings', 'playlist'])
    assert.equal(catalogRequest({ view }), undefined);
  assert.equal(catalogRequest({ view: 'search', tab: 'local', q: 'local' }), undefined);
  assert.deepEqual(catalogRequest({ view: 'search', tab: 'song', q: '青' }), {
    kind: 'song',
    keyword: '青',
  });
});
test('repeated result pages do not duplicate rows', () => {
  const start = [first];
  assert.deepEqual(appendPage(start, [first, second, second]), [first, second]);
  assert.deepEqual(start, [first]);
});
test('language bundles define the same keys and formatting arguments', () => {
  assert.deepEqual(Object.keys(zh).sort(), Object.keys(en).sort());
  for (const key of Object.keys(zh)) {
    assert(zh[key] && en[key], key);
    const fields = (s) => (s.match(/\{\w+\}/g) || []).sort();
    assert.deepEqual(fields(zh[key]), fields(en[key]), key);
  }
  assert.equal(durationText(3600, 'en'), '1 hr');
  assert.equal(durationText(66, 'en'), '1 min');
});
test('provider bridge never receives application IPC, credentials or raw media addresses', () => {
  const capability = JSON.parse(
    readFileSync(new URL('../src-tauri/capabilities/main.json', import.meta.url)),
  );
  assert.deepEqual(capability.webviews, ['main']);
  assert.equal(capability.remote, undefined);
  for (const name of ['transport', 'qr-tab', 'panel', 'download']) {
    const body = readFileSync(new URL('../src-tauri/src/qq/' + name + '.js', import.meta.url), 'utf8');
    assert.doesNotMatch(
      body,
      /document\.cookie|localStorage|sessionStorage|__TAURI|\.currentSrc\b|\.src\b|\bfetch\(|XMLHttpRequest/,
    );
    assert.match(body, /location\.origin/);
  }
});
