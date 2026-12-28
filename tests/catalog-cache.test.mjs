import assert from 'node:assert/strict';
import { test } from 'node:test';
import { catalogCache } from '../src/catalog-cache.ts';

const page = { items: [{ mid: '1' }], limited: false };
test('one timer retires idle catalogue pages and logout cancels pending cleanup', async () => {
  const timers = new Set();
  const previous = globalThis.window;
  globalThis.window = {
    setTimeout(fn) {
      timers.add(fn);
      return fn;
    },
    clearTimeout(fn) {
      timers.delete(fn);
    },
  };
  try {
    const cache = catalogCache(16, 0);
    await cache.get('1', async () => page);
    await cache.get('2', async () => page);
    assert.equal(timers.size, 1);
    const [run] = timers;
    timers.delete(run);
    run();
    assert.equal(timers.size, 0);
    await cache.get('3', async () => page);
    assert.equal(timers.size, 1);
    cache.clear();
    assert.equal(timers.size, 0);
  } finally {
    if (previous === undefined) delete globalThis.window;
    else globalThis.window = previous;
  }
});

test('coalesce simultaneous queries, force refresh and invalidate on session changes', async () => {
  const cache = catalogCache();
  let calls = 0;
  const read = async () => ({ ...page, name: String(++calls) });
  const one = cache.get('list', read);
  const two = cache.get('list', read);
  assert.strictEqual(one, two);
  await one;
  assert.equal((await cache.get('list', read)).name, '1');
  assert.equal((await cache.get('list', read, true)).name, '2');
  cache.clear();
  assert.equal((await cache.get('list', read)).name, '3');
});
test('late completion after logout cannot overwrite a new account', async () => {
  const cache = catalogCache();
  let reject;
  const old = cache.get(
    'list',
    () =>
      new Promise((_, fail) => {
        reject = fail;
      }),
  );
  cache.clear();
  await cache.get('list', async () => page);
  reject(Error('expired'));
  await assert.rejects(old);
  assert.deepEqual(await cache.get('list', assert.fail), page);
});
test('limited, empty, expired and evicted pages are fetched again', async () => {
  const cache = catalogCache(1);
  await cache.get('a', async () => ({ ...page, limited: true }));
  await cache.get('a', async () => ({ items: [] }));
  assert.equal(await cache.get('a', async () => page), page);
  await cache.get('b', async () => page);
  assert.equal((await cache.get('a', async () => ({ ...page, name: 'cold' }))).name, 'cold');
  const immediate = catalogCache(4, 0);
  await immediate.get('a', async () => page);
  assert.equal((await immediate.get('a', async () => ({ ...page, name: 'expired' }))).name, 'expired');
});
