<template>
  <div class="shortcut-workspace">
    <div class="setting-row"><div><strong>启用全局快捷键</strong><p>修改后请保存并应用。仅注册已开启且设置了组合键的操作。</p></div><button class="switch" :class="{ on: draft.enabled }" role="switch" aria-label="启用全局快捷键" :aria-checked="draft.enabled" :disabled="busy" @click="draft.enabled = !draft.enabled"><span /></button></div>
    <div class="shortcut-list">
      <div v-for="binding in draft.bindings" :key="binding.action" class="shortcut-row">
        <div class="shortcut-label"><strong>{{ label(binding.action) }}</strong><small :class="{ failed: !!status.errors[binding.action] }">{{ status.errors[binding.action] || (status.active[binding.action] ? `已生效：${displayShortcut(status.active[binding.action]!)}` : '未启用') }}</small></div>
        <button class="switch" :class="{ on: binding.enabled }" role="switch" :aria-label="label(binding.action)" :aria-checked="binding.enabled" :disabled="busy" @click="binding.enabled = !binding.enabled"><span /></button>
        <input :value="recording === binding.action ? '请按组合键…' : displayShortcut(binding.shortcut)" class="shortcut-input" :class="{ recording: recording === binding.action }" :aria-label="`${label(binding.action)}组合键`" placeholder="未设置，点击录入" readonly :disabled="busy" @click="startRecording(binding.action)" @keydown="record($event, binding)" @blur="stopRecording" />
        <button v-if="defaultKey(binding.action)" class="shortcut-text" :disabled="busy" @click="restore(binding)">恢复默认</button><button v-else class="shortcut-text" :disabled="busy || !binding.shortcut" @click="binding.shortcut = ''">清除</button>
      </div>
    </div>
    <p class="shortcut-help">录入时按 Esc 取消；不按修饰键的 Backspace/Delete 清除。请使用包含 Ctrl 或 Alt 的组合键，避开 Windows 键和 F12。</p>
    <div class="shortcut-footer"><span role="status" class="save-message">{{ message }}</span><div class="footer-actions"><button class="button secondary" :disabled="busy" @click="cancel">取消</button><button class="button primary" :disabled="busy" @click="save">{{ busy ? '正在应用…' : '保存并应用' }}</button></div></div>
  </div>
</template>
<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { SHORTCUT_ACTIONS, defaultShortcuts, displayShortcut, recordedShortcut, useShortcuts, type ShortcutAction, type ShortcutBinding, type ShortcutStatus } from '../shortcuts';
const { status, accept } = useShortcuts();
const draft = ref(defaultShortcuts()), busy = ref(false), message = ref(''), recording = ref<ShortcutAction | null>(null);
let timer: ReturnType<typeof setTimeout> | undefined, captureTimer: ReturnType<typeof setTimeout> | undefined;
let disposed = false, captureGeneration = 0, reloadGeneration = 0;
const unlisteners: UnlistenFn[] = [];
const label = (action: ShortcutAction) => SHORTCUT_ACTIONS.find(row => row[0] === action)![1];
const defaultKey = (action: ShortcutAction) => SHORTCUT_ACTIONS.find(row => row[0] === action)![2];
function say(text: string) { clearTimeout(timer); message.value = text; if (text) timer = setTimeout(() => { message.value = ''; }, 5000); }
async function reload() {
  const generation = ++reloadGeneration;
  try { const value = await invoke<ShortcutStatus>('get_shortcuts'); if (disposed || generation !== reloadGeneration) return; accept(value); draft.value = JSON.parse(JSON.stringify(status.value.config)); }
  catch (error) { say(String(error)); }
}
async function stopRecording() {
  captureGeneration++; recording.value = null; clearTimeout(captureTimer);
  try { await invoke('set_shortcut_capture', { enabled: false }); } catch (error) { if (!disposed) say(String(error)); }
}
async function startRecording(action: ShortcutAction) {
  const generation = ++captureGeneration;
  try {
    await invoke('set_shortcut_capture', { enabled: true });
    if (disposed || generation !== captureGeneration) return;
    recording.value = action;
    clearTimeout(captureTimer); captureTimer = setTimeout(() => { void stopRecording(); }, 30000);
  } catch (error) { say(String(error)); }
}
function record(event: KeyboardEvent, binding: ShortcutBinding) {
  if (recording.value !== binding.action) { if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); void startRecording(binding.action); } return; }
  event.preventDefault(); event.stopPropagation();
  if (event.key === 'Escape') { void stopRecording(); return; }
  if (!event.ctrlKey && !event.altKey && !event.shiftKey && ['Backspace', 'Delete'].includes(event.key)) { binding.shortcut = ''; void stopRecording(); return; }
  const value = recordedShortcut(event);
  if (value) { binding.shortcut = value; void stopRecording(); }
}
function restore(binding: ShortcutBinding) { void stopRecording(); binding.shortcut = defaultKey(binding.action); }
async function save() {
  await stopRecording(); busy.value = true; reloadGeneration++;
  try { const value = await invoke<ShortcutStatus>('save_shortcuts', { config: draft.value }); accept(value); draft.value = structuredClone(value.config); say('快捷键已保存并应用'); }
  catch (error) { say(String(error)); }
  finally { busy.value = false; }
}
async function cancel() { await stopRecording(); await reload(); say(''); }
function onBlur() { void stopRecording(); }
onMounted(async () => {
  const subscriptions: [string, (event: { payload: any }) => void][] = [
    ['settings-opened', () => { void cancel(); }], ['settings-closed', () => { void cancel(); }],
    ['shortcut-captured', event => { const binding = draft.value.bindings.find(b => b.action === recording.value); if (binding) { binding.shortcut = event.payload; void stopRecording(); } }],
    ['shortcut-action-error', event => say(String(event.payload))],
  ];
  for (const [event, handler] of subscriptions) { const off = await listen(event, handler); if (disposed) off(); else unlisteners.push(off); }
  if (disposed) return;
  window.addEventListener('blur', onBlur); await reload();
});
onUnmounted(() => { disposed = true; reloadGeneration++; void stopRecording(); clearTimeout(timer); unlisteners.forEach(off => off()); window.removeEventListener('blur', onBlur); });
</script>
<style scoped>
.shortcut-workspace { flex: 1; min-height: 0; display: flex; flex-direction: column; }
.setting-row { min-height: 68px; display: flex; align-items: center; justify-content: space-between; gap: 16px; border-bottom: 1px solid #e7e7ec; }
.setting-row p, .shortcut-help { font-size: 12px; color: #777782; line-height: 1.6; margin: 6px 0; }
.shortcut-list { overflow-y: auto; min-height: 0; padding-right: 4px; }
.shortcut-row { min-height: 44px; display: flex; align-items: center; gap: 16px; border-bottom: 1px solid #eeeef2; }
.shortcut-label { flex: 1; min-width: 165px; } strong { font-weight: 500; font-size: 13px; }
.shortcut-label small { display: block; font-size: 11px; color: #888893; margin-top: 3px; } .shortcut-label small.failed { color: #bf357c; }
.shortcut-input { width: 205px; min-width: 150px; box-sizing: border-box; border: 1px solid #d0d0d7; border-radius: 5px; padding: 7px 9px; font-size: 12px; background: white; cursor: pointer; text-align: center; }
.shortcut-input:focus, .shortcut-input.recording { outline: 1px solid #d13c86; border-color: #d13c86; }
.shortcut-text { min-width: 54px; padding: 4px 0; border: 0; background: none; color: #bf357c; font-size: 12px; cursor: pointer; } button:disabled { opacity: .45; cursor: default; }
.switch { width: 34px; height: 20px; padding: 2px; border: none; border-radius: 12px; background: #c4c4ce; cursor: pointer; flex: 0 0 auto; }.switch span { display: block; width: 16px; height: 16px; border-radius: 50%; background: white; transition: transform .15s; }.switch.on { background: #d13c86; }.switch.on span { transform: translateX(14px); }
.shortcut-footer { margin-top: auto; padding-top: 10px; display: flex; align-items: center; justify-content: space-between; gap: 12px; }.save-message { font-size: 12px; color: #bf357c; }.footer-actions { display: flex; gap: 9px; }.button { min-width: 70px; height: 32px; padding: 0 14px; border-radius: 5px; font-size: 13px; cursor: pointer; }.button.secondary { border: 1px solid #d0d0d5; background: white; color: #5d5d65; }.button.primary { border: 0; background: #d13c86; color: white; }
</style>
