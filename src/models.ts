export type Track = {
  id: number;
  title: string;
  artist: string;
  album: string;
  duration: number;
  liked: boolean;
  hasCover: boolean;
  accent: string | null;
  mid: string | null;
  albumMid?: string;
  vip?: boolean;
  vipDownload?: boolean;
  art?: ListArt;
};
export type Playlist = { id: number; name: string; tracks: number[] };
export type Bookmark = { id: string; name: string };
export function readBookmarks(json: string): Bookmark[] {
  try {
    const data = JSON.parse(json);
    if (!Array.isArray(data)) return [];
    const saved = new Map<string, Bookmark>();
    for (const entry of data) {
      if (typeof entry?.id !== 'string' || !/^\d{1,19}$/.test(entry.id) || typeof entry.name !== 'string')
        continue;
      const name = entry.name.trim().slice(0, 150);
      if (name && !saved.has(entry.id)) saved.set(entry.id, { id: entry.id, name });
    }
    return [...saved.values()];
  } catch {
    return [];
  }
}
export function playlistId(input: string) {
  return input
    .trim()
    .match(
      /^(?:https:\/\/(?:i2\.)?y\.qq\.com\/(?:n\/ryqq(?:_v2)?\/playlist|a\/playlist)\/)?(\d{1,19})(?:[?#].*)?$/,
    )?.[1];
}
export type Library = { tracks: Track[]; playlists: Playlist[] };
export type Report = {
  added: number;
  updated: number;
  skipped: number;
  filtered: number;
  cancelled: boolean;
};
export type Theme = 'light' | 'dark' | 'system';
export type Language = 'zh' | 'en';
export type Accent = 'space' | 'glow' | 'north' | 'cold';
export type Membership = 'green' | 'super' | 'regular' | 'unknown';
export type ListArt = { cover: string; description: string };
export type Artwork = 'square' | 'disc';
export type Motion = 'fluid' | 'calm' | 'off';
export type Quality = 'standard' | 'hq' | 'sq';
export type Preferences = {
  language: Language;
  theme: Theme;
  accent: Accent;
  motion: Motion;
  quality: Quality;
  minSeconds: number;
  glass: boolean;
  blur: number;
  artwork: Artwork;
};
export const defaults: Preferences = {
  language: 'zh',
  theme: 'light',
  accent: 'space',
  motion: 'fluid',
  quality: 'standard',
  minSeconds: 0,
  glass: false,
  blur: 58,
  artwork: 'square',
};
export type Mode = 'list' | 'one' | 'shuffle';
export type Playback = {
  restored?: Song;
  queue: number[];
  index: number;
  playing: boolean;
  buffering: boolean;
  duration: number;
  actualQuality: Quality | null;
  availableQualities: Quality[];
  position: number;
  volume: number;
  mode: Mode;
};
export type Action =
  | { type: 'enqueue'; id: number; next: boolean }
  | { type: 'quality'; quality: Quality }
  | { type: 'inspectQuality' }
  | { type: 'play'; ids: number[]; index: number }
  | { type: 'jump' | 'remove'; index: number }
  | { type: 'forget'; id: number }
  | { type: 'seek'; seconds: number }
  | { type: 'mode'; mode: Mode }
  | { type: 'volume'; value: number }
  | { type: 'sync' | 'next' | 'previous' | 'clear' | 'toggle' };
export type SearchKind = 'song' | 'album' | 'playlist' | 'singer' | 'local';
export type Kind = Exclude<SearchKind, 'local'> | 'chart' | 'detail' | 'albumSongs' | 'singerSongs';
export type Song = {
  art?: ListArt;
  vip?: boolean;
  vipDownload?: boolean;
  id: number;
  mid: string;
  title: string;
  artist: string;
  album: string;
  duration: number;
  albumMid: string;
};
export type Page = { items: Song[]; hasMore: boolean; name: string; limited: boolean; art?: ListArt };
export type LibrarySync = {
  membership: Membership;
  name: string;
  avatar: string;
  favoritesTotal: number;
  favoritesLimited: boolean;
  favorites: Song[];
  playlists: Song[];
  collected: Song[];
  limited: boolean;
};
export type LoginStatus = {
  ready: boolean;
  signedIn: boolean;
  name: string;
  login: boolean;
  guest: boolean;
};
export type View = 'home' | 'likes' | 'local' | 'search' | 'playlist' | 'collection' | 'settings';
export type Chart = '26' | '27' | '62';
export type Route =
  | { view: 'home'; chart: Chart }
  | { view: 'likes' | 'local' | 'settings' }
  | { view: 'playlist'; id: number }
  | { view: 'search'; q: string; tab: SearchKind }
  | {
      view: 'collection';
      kind: 'detail' | 'albumSongs' | 'singerSongs';
      mid: string;
      title: string;
      art?: ListArt;
    };
export type QQText = { count: number; active: number; lines: { time: number | null; text: string }[] };
export type More = (item: Track, e: MouseEvent | KeyboardEvent, rows: Track[]) => void;
export type MenuTarget = { item: Track; x: number; y: number; rows: Track[]; anchor?: HTMLElement };
export const qualities: Quality[] = ['standard', 'hq', 'sq'];
export function qualityEnabled(player: Playback, online: boolean, level: Quality) {
  return online && !player.buffering && player.availableQualities.includes(level);
}
export function sidebarLists(cloud: LibrarySync, bookmarks: Bookmark[]) {
  const links = new Map<string, { mid: string; title: string; art?: ListArt; artist?: string }>();
  for (const song of [...cloud.playlists, ...cloud.collected]) {
    if (song.mid && !links.has(song.mid)) links.set(song.mid, song);
  }
  for (const item of bookmarks)
    if (!links.has(item.id)) links.set(item.id, { mid: item.id, title: item.name });
  return Array.from(links.values());
}
export function hasText(lines: { text: string }[]) {
  const marker =
    /^(?:(?:此歌曲为|此歌为|本歌曲为)?纯音乐(?:[,，、\s]*(?:敬?请欣赏|无歌词))?|(?:此歌曲)?暂无歌词|no lyrics)[!！.。~～]*$/i;
  let hasWords = false;
  for (const { text } of lines) {
    const line = text.trim();
    if (marker.test(line)) return false;
    if (line && !/^\[?instrumental\]?$/i.test(line)) hasWords = true;
  }
  return hasWords;
}
export type Lyric = { time: number; text: string };
export const emptyPlayer: Playback = {
  queue: [],
  index: 0,
  position: 0,
  volume: 0.65,
  mode: 'list',
  playing: false,
  buffering: false,
  duration: 0,
  actualQuality: null,
  availableQualities: [],
};

export function canTransport(p: Pick<Playback, 'index' | 'queue'>, current?: Track) {
  return (
    !!current &&
    Number.isInteger(p.index) &&
    p.index >= 0 &&
    p.index < p.queue.length &&
    p.queue[p.index] === current.id
  );
}

export function asTrack(item: Song, liked: boolean): Track {
  return { ...item, hasCover: false, liked, accent: null };
}

export function appendPage(previous: Song[], items: Song[]) {
  const seen = new Set(previous.map((s) => s.mid));
  return previous.concat(
    items.filter((item) => {
      if (seen.has(item.mid)) return false;
      seen.add(item.mid);
      return true;
    }),
  );
}

export function mergedLikes(data: Library, cloud: Song[]) {
  const pinned = data.tracks.filter((t) => t.liked);
  const ids = new Set(pinned.map((t) => t.mid).filter(Boolean));
  return [...cloud.filter((item) => !ids.has(item.mid)).map((item) => asTrack(item, true)), ...pinned];
}

export function catalogRequest(route: Route): { kind: Kind; keyword: string } | undefined {
  if (route.view === 'home') return { kind: 'chart', keyword: route.chart };
  if (route.view === 'collection') return { kind: route.kind, keyword: route.mid };
  if (route.view === 'search' && route.tab !== 'local') return { kind: route.tab, keyword: route.q };
}

export function clock(seconds: number) {
  const s = Number.isFinite(seconds) ? Math.max(0, Math.floor(seconds)) : 0;
  return String(Math.floor(s / 60)).padStart(2, '0') + ':' + String(s % 60).padStart(2, '0');
}

export function durationText(seconds: number, locale: Language = 'zh') {
  if (locale === 'en')
    return seconds < 60
      ? Math.floor(seconds) + ' sec'
      : [
          Math.floor(seconds / 3600) && Math.floor(seconds / 3600) + ' hr',
          Math.floor((seconds % 3600) / 60) && Math.floor((seconds % 3600) / 60) + ' min',
        ]
          .filter(Boolean)
          .join(' ');
  if (seconds < 60) return Math.floor(seconds) + ' 秒';
  const hours = Math.floor(seconds / 3600);
  const mins = Math.floor((seconds % 3600) / 60);
  const secs = Math.floor(seconds % 60);
  return [hours && hours + ' 小时', mins && mins + ' 分钟', !hours && secs && secs + ' 秒']
    .filter(Boolean)
    .join(' ');
}

export function parseLrc(source: string): Lyric[] {
  const offset = Number(source.match(/\[offset:\s*([+-]?\d+)\]/i)?.[1] || 0) / 1000;
  const result: Lyric[] = [];
  for (const line of source.split(/\r?\n/)) {
    const pattern = /\[(\d{1,4}):([0-5]\d)(?:[.:](\d{1,3}))?\]/g;
    const text = line.replace(pattern, '').trim();
    if (!text) continue;
    for (const match of line.matchAll(pattern)) {
      const time = Number(match[1]) * 60 + Number(match[2]) + Number('0.' + (match[3] || '0')) - offset;
      result.push({ time: Math.max(0, time), text });
    }
  }
  return result.sort((a, b) => a.time - b.time);
}

export function activeLine(lines: Lyric[], position: number): number {
  let low = 0,
    high = lines.length;
  while (low < high) {
    const mid = (low + high) >>> 1;
    if (lines[mid].time <= position) low = mid + 1;
    else high = mid;
  }
  return low - 1;
}

export function libraryView(data: Library, view: View, list: number | null, filter: string) {
  let rows = data.tracks;
  if (view === 'likes') rows = rows.filter((t) => t.liked);
  if (view === 'local' || view === 'search') rows = rows.filter((t) => !t.mid);
  if (view === 'playlist') {
    const map = new Map(rows.map((t) => [t.id, t]));
    rows = (data.playlists.find((p) => p.id === list)?.tracks || [])
      .map((id) => map.get(id))
      .filter((t): t is Track => t !== undefined);
  }
  const query = filter.toLowerCase().trim();
  return !query
    ? rows
    : rows.filter((t) => [t.title, t.artist, t.album].some((x) => x.toLowerCase().includes(query)));
}

export function visibleRange(count: number, scroll: number, height: number, row: number) {
  const lo = Math.floor(Math.max(0, scroll) / row);
  return {
    start: Math.min(count, Math.max(0, lo - 5)),
    end: Math.min(count, lo + Math.ceil(height / row) + 6),
  };
}
