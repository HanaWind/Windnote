import { test } from 'node:test';
import assert from 'node:assert/strict';
import { emptyPlayer, qualityEnabled, sidebarLists, hasText, parseLrc, activeLine } from '../src/models.ts';

test('the player can only request a supported option on a ready, online track', () => {
  const playback = { ...emptyPlayer, actualQuality: 'standard', availableQualities: ['standard', 'hq'] };
  assert(qualityEnabled(playback, true, 'hq'));
  assert(!qualityEnabled(playback, true, 'sq'));
  assert(!qualityEnabled(playback, false, 'standard'));
  assert(!qualityEnabled({ ...playback, buffering: true }, true, 'hq'));
  assert(!qualityEnabled(emptyPlayer, true, 'standard'));
});

test('created, collected and bookmarked playlists have a stable order and a single entry per provider id', () => {
  const art = { cover: 'https://qpic.y.qq.com/music_cover/example', description: 'Test' };
  const own = { mid: '21', title: 'Home', art },
    collected = { mid: '22', title: 'Away' };
  const cloud = { playlists: [own], collected: [collected, { mid: '21', title: 'Duplicate' }] };
  const links = sidebarLists(cloud, [
    { id: '22', name: 'Copy' },
    { id: '23', name: 'Folder' },
  ]);
  assert.deepEqual(links, [own, collected, { mid: '23', title: 'Folder' }]);
  assert.deepEqual(cloud.playlists, [own]);
});

test('instrumental and missing-lyric markers never become fake scrolling lines', () => {
  for (const marker of [
    '纯音乐',
    '此歌曲为纯音乐，请欣赏。',
    '纯音乐, 敬请欣赏!',
    '  暂无歌词 ',
    'Instrumental',
    '[Instrumental]',
    'No lyrics.',
    '  ',
  ]) {
    assert(!hasText([{ text: marker }]), marker);
  }
  assert(!hasText([]));
  assert(hasText([{ text: 'Instrumental' }, { text: 'test line' }]));
  assert(hasText([{ text: '纯音乐合集 · 2026' }]));
  const lines = parseLrc('[00:09.00]two\n[00:01.00]one');
  assert.equal(activeLine(lines, 9.5), 1);
  assert.equal(activeLine(lines, 1.1), 0);
});
