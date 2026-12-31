import { onMounted, onUnmounted, ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

export const SHORTCUT_ACTIONS = [
  ['toggleVisibility', '显示/隐藏歌词面板', 'Ctrl+Alt+L'],
  ['toggleLock', '锁定/解锁面板', 'Ctrl+Alt+K'],
  ['toggleTaskbar', '切换任务栏歌词', 'Ctrl+Alt+T'],
  ['lyricsEarlier', '歌词提前 500ms', ''], ['lyricsLater', '歌词延后 500ms', ''],
  ['toggleTranslation', '歌词翻译', ''], ['togglePronunciation', '歌词注音', ''],
  ['openSettings', '打开设置', ''], ['refetchLyrics', '重新获取歌词', ''],
  ['playPause', '播放/暂停', ''], ['prevTrack', '上一曲', ''], ['nextTrack', '下一曲', ''],
] as const;
export type ShortcutAction = typeof SHORTCUT_ACTIONS[number][0];
export interface ShortcutBinding { action: ShortcutAction; enabled: boolean; shortcut: string }
export interface ShortcutConfig { enabled: boolean; bindings: ShortcutBinding[] }
export interface ShortcutStatus { config: ShortcutConfig; active: Partial<Record<ShortcutAction, string>>; errors: Partial<Record<ShortcutAction, string>>; revision: number }
export function defaultShortcuts(): ShortcutConfig {
  return { enabled: false, bindings: SHORTCUT_ACTIONS.map(([action, , shortcut]) => ({ action, enabled: false, shortcut })) };
}
export function displayShortcut(value: string) {
  const punctuation: Record<string, string> = { Equal: '=', Minus: '-', Comma: ',', Period: '.', Semicolon: ';', Slash: '/', Backquote: '`', BracketLeft: '[', BracketRight: ']', Backslash: '\\', Quote: "'" };
  return value.split('+').map(key => punctuation[key] ?? key.replace(/^Key(?=[A-Z]$)/, '').replace(/^Digit(?=\d$)/, '').replace(/^Control$/i, 'Ctrl').replace(/^Arrow/, '')).join(' + ');
}
export function recordedShortcut(event: KeyboardEvent): string | null {
  if (event.metaKey || !event.ctrlKey && !event.altKey || ['ControlLeft', 'ControlRight', 'ShiftLeft', 'ShiftRight', 'AltLeft', 'AltRight', 'MetaLeft', 'MetaRight', 'F12'].includes(event.code)) return null;
  if (!/^(Key[A-Z]|Digit\d|F(?:[1-9]|1\d|2[0-4])|Arrow(?:Up|Down|Left|Right)|Space|Home|End|PageUp|PageDown|Insert|Delete|Backspace|Enter|Tab|Equal|Minus|Comma|Period|Semicolon|Slash|Backquote|BracketLeft|BracketRight|Backslash|Quote|Numpad(?:\d|Add|Decimal|Divide|Enter|Multiply|Subtract))$/.test(event.code)) return null;
  return [event.ctrlKey && 'Ctrl', event.altKey && 'Alt', event.shiftKey && 'Shift', event.code === 'NumpadEnter' ? 'Enter' : event.code].filter(Boolean).join('+');
}
export function useShortcuts() {
  const status = ref<ShortcutStatus>({ config: defaultShortcuts(), active: {}, errors: {}, revision: -1 });
  let unlisten: UnlistenFn | undefined;
  let disposed = false;
  function accept(value: ShortcutStatus) { if (value && value.revision >= status.value.revision) status.value = value; }
  onMounted(async () => {
    try {
      const listener = await listen<ShortcutStatus>('shortcuts-changed', event => accept(event.payload));
      if (disposed) { listener(); return; } unlisten = listener;
      accept(await invoke<ShortcutStatus>('get_shortcuts'));
    } catch (error) { console.error('读取快捷键状态失败', error); }
  });
  onUnmounted(() => { disposed = true; unlisten?.(); });
  const hint = (action: ShortcutAction, title: string) => status.value.active[action] ? `${title}（${displayShortcut(status.value.active[action]!)}）` : title;
  return { status, accept, hint };
}
