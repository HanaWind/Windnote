import assert from 'node:assert/strict';
import { test } from 'node:test';
import { trackActivity } from '../src/activity.ts';

function monitor(t) {
  t.mock.timers.enable({ apis: ['Date', 'setTimeout'] });
  const win = Object.assign(new EventTarget(), {
    document: Object.assign(new EventTarget(), { hidden: false, hasFocus: () => true }),
    performance: { now: Date.now },
    setTimeout,
    clearTimeout,
  });
  const calls = [];
  const dispose = trackActivity(win, (idle) => calls.push(idle));
  t.after(dispose);
  const event = (name) => win.dispatchEvent(new Event(name));
  const show = (visible) => {
    win.document.hidden = !visible;
    win.document.dispatchEvent(new Event('visibilitychange'));
  };
  const focus = (value) => {
    win.document.hasFocus = () => value;
    event(value ? 'focus' : 'blur');
  };
  return { calls, event, show, focus, dispose, tick: (ms) => t.mock.timers.tick(ms) };
}

test('overlapping online startup hints are released on first interaction', (t) => {
  const { calls, event, dispose, show, tick } = monitor(t);
  dispose.release();
  dispose.release();
  tick(32000);
  assert.deepEqual(calls, [true]);
  event('wheel');
  show(false);
  dispose.release();
  assert.deepEqual(calls, [true, false]);
});

test('idle memory hints follow user activity without one IPC per pointer event', (t) => {
  const { calls, event, tick } = monitor(t);
  tick(20_000);
  for (let i = 0; i < 200; i++) event('pointermove');
  tick(10_000);
  tick(19_999);
  assert.deepEqual(calls, []);
  tick(1);
  tick(60_000);
  assert.deepEqual(calls, [true]);
  for (const input of ['wheel', 'keydown', 'pointerdown', 'pointermove']) {
    event(input);
    event(input);
    assert.deepEqual(calls.splice(0), [true, false]);
    tick(30_000);
  }
});
test('brief blur cancels the background hint, sustained blur saves memory and focus restores', (t) => {
  const { calls, event, focus, tick } = monitor(t);
  focus(false);
  tick(5_000);
  focus(true);
  tick(3_000);
  assert.deepEqual(calls, []);
  focus(false);
  tick(6_000);
  event('pointermove');
  assert.deepEqual(calls, [true]);
  focus(true);
  tick(29_999);
  assert.deepEqual(calls, [true, false]);
});
test('tray visibility owns the memory target while hidden and cleanup stops further work', (t) => {
  const { calls, event, show, dispose, tick } = monitor(t);
  tick(20_000);
  show(false);
  tick(60_000);
  event('keydown');
  assert.deepEqual(calls, []);
  show(true);
  tick(30_000);
  assert.deepEqual(calls, [true]);
  show(false);
  show(true);
  tick(10_000);
  dispose();
  event('wheel');
  tick(60_000);
  assert.deepEqual(calls, [true]);
});
