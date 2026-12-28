import assert from 'node:assert/strict';
import { test } from 'node:test';
import { scrollList } from '../src/scroll.ts';

function list(motion = 'fluid') {
  let frame,
    time = 0,
    pages = 0;
  const win = {
    requestAnimationFrame: (fn) => {
      frame = fn;
      return 1;
    },
    cancelAnimationFrame: () => {
      frame = undefined;
    },
    matchMedia: () => ({ matches: false }),
    performance: { now: () => time },
  };
  const node = Object.assign(new EventTarget(), {
    ownerDocument: { defaultView: win, documentElement: { dataset: { motion } } },
    clientHeight: 300,
    scrollHeight: 1000,
    scrollTop: 0,
  });
  const dispose = scrollList(node, () => pages++);
  const wheel = (deltaY, extra = {}) => {
    const event = Object.assign(new Event('wheel', { cancelable: true }), {
      deltaY,
      deltaX: 0,
      deltaMode: 0,
      ...extra,
    });
    node.dispatchEvent(event);
    return event.defaultPrevented;
  };
  return {
    node,
    wheel,
    dispose,
    pages: () => pages,
    tick: (n) => {
      time = n;
      frame?.(time);
    },
  };
}

test('a wheel burst accelerates, decelerates and respects a manual scrollbar drag', () => {
  const { node, wheel, tick, dispose } = list();
  assert(wheel(120));
  const distances = [];
  for (let t = 20; t <= 240; t += 20) {
    const before = node.scrollTop;
    tick(t);
    distances.push(node.scrollTop - before);
  }
  assert(distances[0] < distances[2] && distances[2] < distances[5]);
  assert(distances[5] > distances[8] && distances[8] > distances[10]);
  assert.equal(node.scrollTop, 120);
  wheel(120);
  node.scrollTop = 50;
  tick(260);
  assert.equal(node.scrollTop, 50);
  dispose();
  assert(!wheel(120));
});

test('continuing a burst preserves velocity, fine deltas and the exact endpoint', () => {
  const { node, wheel, tick, dispose } = list();
  wheel(120);
  tick(109);
  const a = node.scrollTop;
  tick(110);
  const b = node.scrollTop;
  wheel(120);
  wheel(120);
  tick(111);
  assert(Math.abs(node.scrollTop - b - (b - a)) < 0.05);
  tick(400);
  assert.equal(node.scrollTop, 360);
  for (let i = 0; i < 40; i++) {
    wheel(2);
    tick(405 + i * 5);
  }
  assert(node.scrollTop > 360 && node.scrollTop <= 440);
  tick(750);
  assert.equal(node.scrollTop, 440);
  wheel(200);
  tick(800);
  const turn = node.scrollTop;
  wheel(-80);
  tick(1100);
  assert.equal(node.scrollTop, turn - 80);
  dispose();
});

test('request another page only for downward intent at the bottom, including native scroll', () => {
  for (const mode of ['fluid', 'off']) {
    const { node, wheel, tick, pages, dispose } = list(mode);
    node.scrollTop = 660;
    assert.equal(wheel(120), mode === 'fluid');
    tick(220);
    assert.equal(pages(), 0);
    node.scrollTop = 700;
    assert(!wheel(120, { ctrlKey: true }));
    assert(!wheel(120, { deltaX: 180 }));
    assert.equal(wheel(-10), mode === 'fluid');
    assert.equal(pages(), 0);
    assert(!wheel(7));
    assert.equal(pages(), 1);
    node.dispatchEvent(Object.assign(new Event('keydown'), { key: 'PageDown' }));
    assert.equal(pages(), 2);
    dispose();
  }
});
