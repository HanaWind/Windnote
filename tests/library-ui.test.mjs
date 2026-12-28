import assert from 'node:assert/strict';
import { test } from 'node:test';
import { createArtCache } from '../src/artwork.ts';
import { favoriteMids, outsideViewport, combinePage, sidebarGroups, libraryView } from '../src/models.ts';

test('local order uses first import, pinyin and natural numbers without rewriting other lists', () => {
  const data = {
    tracks: [
      { id: 8, title: 'B', mid: 'cloud' },
      { id: 6, title: 'Track 2' },
      { id: 4, title: 'Track 10' },
      { id: 3, title: '张' },
      { id: 2, title: '安' },
      { id: 1, title: 'alpha' },
    ],
    playlists: [{ id: 1, tracks: [3, 8, 2] }],
  };
  const ids = (order) => libraryView(data, 'local', null, '', order).map((t) => t.id);
  assert.deepEqual(ids(), [6, 4, 3, 2, 1]);
  assert.deepEqual(ids('oldest'), [1, 2, 3, 4, 6]);
  const ascending = ids('titleAsc');
  assert.deepEqual(
    ascending.filter((i) => i !== 2 && i !== 3),
    [1, 6, 4],
  );
  assert(ascending.indexOf(2) < ascending.indexOf(3));
  assert.deepEqual(ids('titleDesc'), ascending.toReversed());
  data.tracks[1].title = 'A new tag';
  assert.deepEqual(ids('newest'), [6, 4, 3, 2, 1]);
  assert.deepEqual(
    libraryView(data, 'playlist', 1, '', 'oldest').map((t) => t.id),
    [3, 8, 2],
  );
  assert.deepEqual(
    data.tracks.map((t) => t.id),
    [8, 6, 4, 3, 2, 1],
  );
});

test('queue and search share favorites without treating local ids or unliked pins as cloud likes', () => {
  const data = {
    tracks: [
      { mid: 'A', liked: true },
      { mid: 'B', liked: false },
      { mid: null, liked: true },
    ],
  };
  const favorites = [{ mid: 'A' }, { mid: 'C' }];
  assert.deepEqual([...favoriteMids(data, favorites)], ['A', 'C']);
  assert.deepEqual([...favoriteMids(data, [])], ['A']);
});

const flush = () => new Promise((resolve) => setImmediate(resolve));

test('queue previews paint a cached cover before first layout without starting extra decodes', async () => {
  let calls = 0;
  const subscribe = createArtCache(async () => {
    calls++;
    return 'data:image/jpeg;base64,AA==';
  });
  let output;
  const paint = (value) => (output = value);
  assert.equal(subscribe(2, paint, true), undefined);
  assert.equal(calls, 0);
  subscribe(2, paint);
  await flush();
  output = undefined;
  const release = subscribe(2, paint, true);
  assert.equal(output, 'data:image/jpeg;base64,AA==');
  assert.equal(calls, 1);
  release();
});

test('search pages retain provider order and ignore duplicates without mutating cached results', () => {
  const result = {
    items: [{ mid: '1' }, { mid: '1' }, { mid: '2' }],
    hasMore: true,
    name: 'Name',
    art: { cover: 'example' },
  };
  const first = combinePage(undefined, result, 1);
  const next = combinePage(first, { items: [{ mid: '2' }, { mid: '3' }], hasMore: true }, 2);
  assert.equal(first.items.length, 2);
  assert.equal(result.items.length, 3);
  assert.equal(next.name, result.name);
  assert.deepEqual(next.art, result.art);
  assert.deepEqual(
    next.items.map((s) => s.mid),
    ['1', '2', '3'],
  );
  assert.equal(next.hasMore, true);
});

test('repeated and empty pages stop automatic paging', () => {
  const first = { items: [{ mid: '1' }], hasMore: true };
  assert.equal(combinePage(first, first, 2).hasMore, false);
  assert.equal(combinePage(first, { items: [], hasMore: true }, 2).hasMore, false);
  assert.equal(combinePage(first, { items: [{ mid: '2' }], hasMore: true }, 200).hasMore, false);
});

test('the locator appears only when no pixel of the playing row is visible', () => {
  for (const row of [60, 57]) {
    const index = 4;
    const start = index * row;
    const end = start + row;
    const height = row * 3;
    assert.equal(outsideViewport(index, start, height, row), false);
    assert.equal(outsideViewport(index, end - 0.5, height, row), false);
    assert.equal(outsideViewport(index, start - height + 0.5, height, row), false);
    assert.equal(outsideViewport(index, end, height, row), true);
    assert.equal(outsideViewport(index, start - height, height, row), true);
    assert.equal(outsideViewport(-1, start, height, row), false);
    assert.equal(outsideViewport(index, start, 0, row), false);
  }
});

test('created playlists take precedence over saved or pinned duplicates', () => {
  const own = { mid: '123', title: 'Built here' };
  const saved = { mid: '124', title: 'Saved here' };
  const source = { playlists: [own], collected: [saved, { ...own, title: 'duplicate' }] };
  const groups = sidebarGroups(source, [
    { id: '123', name: 'Pinned twice' },
    { id: '125', name: 'External list' },
  ]);
  assert.deepEqual(groups.created, [own]);
  assert.deepEqual(groups.saved, [saved, { mid: '125', title: 'External list' }]);
});

test('a pinned cloud Likes directory stays hidden without removing playlists with the same name', () => {
  const groups = sidebarGroups(
    {
      likesIds: ['11'],
      playlists: [
        { mid: '11', title: '我喜欢' },
        { mid: '12', title: '我喜欢' },
      ],
      collected: [{ mid: '13', title: '我喜欢' }],
    },
    [
      { id: '11', name: 'Pinned' },
      { id: '14', name: '我喜欢' },
    ],
  );
  assert.deepEqual(
    groups.created.map((list) => list.mid),
    ['12'],
  );
  assert.deepEqual(
    groups.saved.map((list) => list.mid),
    ['13', '14'],
  );
});

test('the same artwork request shares work and does not update a recycled virtual row', async () => {
  const calls = [];
  const results = [];
  const subscribe = createArtCache(async (key) => {
    calls.push(key);
    return String(key);
  });
  const stop = subscribe(7, () => results.push('stale'));
  subscribe(7, (entry) => results.push(entry));
  stop();
  await flush();
  subscribe(7, (entry) => results.push(entry));
  subscribe('https://example.invalid/cover', (entry) => results.push(entry));
  await flush();
  assert.deepEqual(calls, [7, 'https://example.invalid/cover']);
  assert.deepEqual(results, ['7', '7', 'https://example.invalid/cover']);
});

test('rapid scrolling drops pending artwork jobs and limits simultaneous work', async () => {
  const calls = [];
  const subscribe = createArtCache(async (key) => {
    calls.push(key);
    return String(key);
  });
  for (let i = 0; i < 4; i++) subscribe(i, () => {});
  const stop = subscribe(4, () => {});
  subscribe(5, () => {});
  stop();
  assert.deepEqual(calls, [0, 1]);
  await flush();
  assert.deepEqual(calls, [0, 1, 2, 3, 5]);
});

test('LRU eviction closes the oldest decoded bitmap and preserves recently used artwork', async () => {
  const closed = [];
  const subscribe = createArtCache(
    async (key) => ({
      height: 1,
      width: 1,
      close: () => closed.push(key),
    }),
    8,
  );
  for (const key of ['a', 'b', 'a', 'c']) {
    subscribe(key, () => {});
    await flush();
  }
  assert.deepEqual(closed, ['b']);
});

test('missing covers do not trigger a retry storm or stop other loads', async () => {
  const calls = [];
  const results = [];
  const subscribe = createArtCache(async (key) => {
    calls.push(key);
    if (key === 'bad') throw new Error('offline');
    return key;
  });
  for (const key of ['bad', 'bad', 'ok']) {
    subscribe(key, (entry) => results.push(entry));
    await flush();
  }
  assert.deepEqual(calls, ['bad', 'ok']);
  assert.deepEqual(results, [undefined, undefined, 'ok']);
});
