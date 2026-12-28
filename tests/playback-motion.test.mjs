import assert from 'node:assert/strict';
import { test } from 'node:test';
import { createPlaybackClock } from '../src/playback-motion.ts';

test('one display clock advances playback effects in real time and sleeps when hidden or empty', () => {
  let time = 0;
  const timers = new Map();
  const doc = Object.assign(new EventTarget(), { hidden: false });
  const pace = createPlaybackClock({
    document: doc,
    performance: { now: () => time },
    setInterval(fn, delay) {
      assert(delay >= 33);
      timers.set(fn, delay);
      return fn;
    },
    clearInterval(fn) {
      timers.delete(fn);
    },
  });
  const tick = (ms) => {
    time += ms;
    for (const fn of timers.keys()) fn();
  };
  const song = {
    currentTime: 100,
    pause() {
      this.paused = true;
    },
  };
  const disc = { ...song, currentTime: 15 };
  const leaveSong = pace(song);
  const pauseDisc = pace(disc);
  assert.equal(timers.size, 1);
  assert(song.paused && disc.paused);
  tick(200);
  assert.equal(song.currentTime, 300);
  assert.equal(disc.currentTime, 215);
  pauseDisc();
  tick(800);
  assert.equal(disc.currentTime, 215);
  const leaveDisc = pace(disc);
  tick(120);
  assert.equal(disc.currentTime, 335);
  assert.equal(song.currentTime, 1220);
  doc.hidden = true;
  doc.dispatchEvent(new Event('visibilitychange'));
  assert.equal(timers.size, 0);
  doc.hidden = false;
  doc.dispatchEvent(new Event('visibilitychange'));
  assert.equal(timers.size, 1);
  leaveDisc();
  leaveSong();
  assert.equal(timers.size, 0);
  doc.dispatchEvent(new Event('visibilitychange'));
  assert.equal(timers.size, 0);
});
