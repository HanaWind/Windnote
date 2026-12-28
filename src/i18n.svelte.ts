import { zh, type Key } from './locale/zh';
import { en } from './locale/en';
import { defaults, type Preferences, type Language } from './models';

export const prefs = $state<Preferences>({ ...defaults });
const messages: Record<Language, Record<Key, string>> = { zh, en };
export function t(key: Key, vars: Record<string, number | string> = {}) {
  return messages[prefs.language][key].replace(/\{(\w+)\}/g, (_, v) => String(vars[v] ?? ''));
}
export function errorText(e: unknown) {
  const key = String(e);
  return Object.hasOwn(zh, key) ? t(key as Key) : t('failure');
}
export function artistName(name: string) {
  return !name || name === '未知歌手' ? t('unknownArtist') : name;
}
export type { Key };
