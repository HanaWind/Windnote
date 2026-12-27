import { invoke, isTauri } from '@tauri-apps/api/core';
import type {
  Action,
  Bookmark,
  Kind,
  Library,
  ListArt,
  Page,
  Report,
  Track,
  Preferences,
  LibrarySync,
  LoginStatus,
  Quality,
  QQText,
} from './models';

export const desktop = isTauri();
function call<T>(name: string, args?: Record<string, unknown>): Promise<T> {
  if (!desktop) return Promise.reject('desktopOnly');
  return invoke<T>(name, args);
}

export const api = {
  hide: () => call<void>('hide'),
  background: (hidden: boolean) => call<void>('background', { hidden }),
  memoryIdle: (idle: boolean) => call<void>('memory_idle', { idle }),
  library: () => call<Library>('library'),
  sidebarArt: (ids: string[]) => call<Record<string, ListArt>>('qq_sidebar_art', { ids }),
  cover: (id: number) => call<string>('cover', { id }),
  lyrics: (id: number) => call<string>('lyrics', { id }),
  qqLyrics: (mid: string, cursorOnly = false) => call<QQText | null>('qq_lyrics', { mid, cursorOnly }),
  download: (id: number, quality?: Quality) =>
    call<Quality[]>('qq_download', { id, quality: quality ?? null }),
  importAudio: (like = false) => call<Report | null>('import_audio', { like }),
  cancelScan: () => call<void>('cancel_scan'),
  favorite: (id: number, liked: boolean) => call<void>('set_liked', { id, liked }),
  pin: (song: Track) => call<void>('pin_song', { song }),
  saveToList: (playlist: number, song: Track) => call<number>('add_online_to_list', { playlist, song }),
  create: (name: string) => call<number>('create_playlist', { name }),
  delete: (id: number) => call<void>('delete_playlist', { id }),
  membership: (playlist: number, track: number, add: boolean) =>
    call<void>('membership', { playlist, track, add }),
  play: (action: Action) => call<void>('player', { action }),
  preferences: () => call<Preferences>('preferences'),
  bookmarks: (legacy: Bookmark[]) => call<Bookmark[]>('bookmarks', { legacy }),
  saveBookmarks: (links: Bookmark[]) => call<void>('save_bookmarks', { links }),
  configure: (value: Preferences) => call<void>('configure', { value }),
  login: () => call<void>('qq_login'),
  loginStatus: ({ x, y, width, height }: DOMRect) =>
    call<LoginStatus>('qq_login_status', { bounds: { x, y, width, height } }),
  closeLogin: () => call<void>('qq_close_login'),
  resume: () => call<boolean>('qq_resume'),
  sync: () => call<LibrarySync>('qq_sync'),
  logout: () => call<void>('qq_logout'),
  query: (kind: Kind, keyword: string, page: number) => call<Page>('qq_query', { kind, keyword, page }),
};
