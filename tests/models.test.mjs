import assert from 'node:assert/strict';
import test from 'node:test';
import { clock, durationText, parseLrc, activeLine, libraryView, visibleRange } from '../src/models.ts';

test('clock handles subsecond precision and long tracks', () => {
  assert.equal(clock(-1), '00:00');
  assert.equal(clock(60.9), '01:00');
  assert.equal(clock(6001), '100:01');
  assert.equal(durationText(3661), '1 小时 1 分钟');
});

test('LRC handles multiple cues, UTF-8 BOM, offsets, empty lines and backwards seeking', () => {
  const lines = parseLrc(
    '\ufeff[ar:测试]\n[offset:+100]\n[00:03.50][01:00.50]乙\n[00:02.1]甲\n[00:10.00] \n[01:85.1]错误',
  );
  assert.deepEqual(
    lines.map((l) => l.text),
    ['甲', '乙', '乙'],
  );
  assert.equal(activeLine(lines, 0), -1);
  assert.equal(activeLine(lines, 3.4), 1);
  assert.equal(activeLine(lines, 61), 2);
  assert.equal(activeLine(lines, 2), 0);
  assert.equal(activeLine([], 1), -1);
});

test('favorites include remote pins but local playback excludes them', () => {
  const a = { id: 1, title: 'June', artist: 'Wind', album: 'Clouds', liked: true, mid: null };
  const b = { ...a, id: 2, mid: 'q1' };
  const c = { ...a, id: 3, liked: false };
  const data = { tracks: [a, b, c], playlists: [{ id: 1, tracks: [3, 4, 1] }] };
  assert.deepEqual(libraryView(data, 'likes', null, ''), [a, b]);
  assert.deepEqual(libraryView(data, 'local', null, ' cLOudS '), [a, c]);
  assert.deepEqual(libraryView(data, 'playlist', 1, ''), [c, a]);
});

test('a thousand tracks need only a viewport of rows', () => {
  assert.deepEqual(visibleRange(0, 0, 600, 60), { start: 0, end: 0 });
  const { start, end } = visibleRange(1000, 29500, 600, 60);
  assert.ok(start < 491 && end >= 502 && end - start <= 21);
  assert.equal(visibleRange(1000, 59400, 600, 60).end, 1000);
});
