<template>
  <div class="shortcut-workspace">
    <div class="setting-row">
      <div class="shortcut-intro">
        <strong>启用全局快捷键</strong>
        <p>打开总开关和对应操作后，快捷键可在软件处于后台时使用。修改后请保存并应用；只有已开启且设置了组合键的操作才会注册，退出软件后自动释放。</p>
        <p>点击输入框录入包含 Ctrl 或 Alt 的组合键，避开 Windows 键和 F12。录入时按 Esc 取消，单按 Backspace / Delete 清除。</p>
      </div>
      <button class="switch" :class="{ on: draft.enabled }" role="switch" aria-label="启用全局快捷键" :aria-checked="draft.enabled" :disabled="busy" @click="draft.enabled = !draft.enabled"><span /></button>
    </div>
    <div class="shortcut-list" role="region" aria-label="快捷键操作列表" tabindex="0">
      <div v-for="binding in draft.bindings" :key="binding.action" class="shortcut-row">
        <div class="shortcut-label"><strong>{{ label(binding.action) }}</strong><small :class="{ failed: !!status.errors[binding.action] }">{{ status.errors[binding.action] || (status.active[binding.action] ? `已生效：${displayShortcut(status.active[binding.action]!)}` : '未启用') }}</small></div>
        <button class="switch" :class="{ on: binding.enabled }" role="switch" :aria-label="label(binding.action)" :aria-checked="binding.enabled" :disabled="busy" @click="binding.enabled = !binding.enabled"><span /></button>
        <input :value="recording === binding.action ? '请按组合键…' : displayShortcut(binding.shortcut)" class="shortcut-input" :class="{ recording: recording === binding.action }" :aria-label="`${label(binding.action)}组合键`" placeholder="未设置，点击录入" readonly :disabled="busy" @click="startRecording(binding.action)" @keydown="record($event, binding)" @blur="stopRecording" />
        <button v-if="defaultKey(binding.action)" class="shortcut-text" :disabled="busy" @click="restore(binding)">恢复默认</button><button v-else class="shortcut-text" :disabled="busy || !binding.shortcut" @click="binding.shortcut = ''">清除</button>
      </div>
    </div>
    <div class="shortcut-footer"><span role="status" class="save-message">{{ message }}</span><div class="footer-actions"><button class="button secondary" :disabled="busy" @click="cancel">取消</button><button class="button primary" :disabled="busy" @click="save">{{ busy ? '正在应用…' : '保存并应用' }}</button></div></div>
  </div>
</template>
<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { SHORTCUT_ACTIONS, defaultShortcuts, displayShortcut, recordedShortcut, useShortcuts, type ShortcutAction, type ShortcutBinding, type ShortcutStatus } from '../shortcuts';
const { status, accept } = useShortcuts();
const draft = ref(defaultShortcuts()), busy = ref(true), message = ref(''), recording = ref<ShortcutAction | null>(null);
let timer: ReturnType<typeof setTimeout> | undefined, captureTimer: ReturnType<typeof setTimeout> | undefined;
let disposed = false, captureGeneration = 0, reloadGeneration = 0;
let captureSessionId: string | null = null, captureOperations = Promise.resolve();
const unlisteners: UnlistenFn[] = [];
const label = (action: ShortcutAction) => SHORTCUT_ACTIONS.find(row => row[0] === action)![1];
const defaultKey = (action: ShortcutAction) => SHORTCUT_ACTIONS.find(row => row[0] === action)![2];
function say(text: string) { if (disposed) return; clearTimeout(timer); message.value = text; if (text) timer = setTimeout(() => { message.value = ''; }, 5000); }
function setCapture(enabled: boolean, sessionId: string) {
  // 每次录入独立标识且按序发送，上一轮迟到的关闭/事件不会影响新一轮。
  const operation = captureOperations.then(() => invoke<void>('set_shortcut_capture', { enabled, sessionId }));
  captureOperations = operation.catch(() => {});
  return operation;
}
async function reload() {
  const generation = ++reloadGeneration;
  try { const value = await invoke<ShortcutStatus>('get_shortcuts'); if (disposed || generation !== reloadGeneration) return; accept(value); draft.value = JSON.parse(JSON.stringify(status.value.config)); }
  catch (error) { say(String(error)); }
}
async function stopRecording() {
  const sessionId = captureSessionId; captureSessionId = null;
  captureGeneration++; recording.value = null; clearTimeout(captureTimer);
  if (!sessionId) return;
  try { await setCapture(false, sessionId); } catch (error) { say(String(error)); }
}
async function startRecording(action: ShortcutAction) {
  if (busy.value || disposed) return;
  void stopRecording();
  const generation = ++captureGeneration;
  const sessionId = crypto.randomUUID(); captureSessionId = sessionId; recording.value = action;
  clearTimeout(captureTimer); captureTimer = setTimeout(() => { void stopRecording(); }, 30000);
  try {
    await setCapture(true, sessionId);
    if (disposed || generation !== captureGeneration) return;
  } catch (error) { if (generation === captureGeneration) { void stopRecording(); say(String(error)); } }
}
function record(event: KeyboardEvent, binding: ShortcutBinding) {
  if (recording.value !== binding.action) { if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); void startRecording(binding.action); } return; }
  event.preventDefault(); event.stopPropagation();
  if (event.key === 'Escape') { void stopRecording(); return; }
  if (!event.ctrlKey && !event.altKey && !event.shiftKey && ['Backspace', 'Delete'].includes(event.key)) { binding.shortcut = ''; void stopRecording(); return; }
  const value = recordedShortcut(event);
  if (value) { binding.shortcut = value; void stopRecording(); }
}
function restore(binding: ShortcutBinding) { if (busy.value || disposed) return; void stopRecording(); binding.shortcut = defaultKey(binding.action); }
async function save() {
  if (busy.value || disposed) return;
  busy.value = true; reloadGeneration++;
  const config = JSON.parse(JSON.stringify(draft.value));
  try { await stopRecording(); const value = await invoke<ShortcutStatus>('save_shortcuts', { config }); if (disposed) return; accept(value); draft.value = structuredClone(value.config); say('快捷键已保存并应用'); }
  catch (error) { say(String(error)); }
  finally { busy.value = false; }
}
async function cancel() {
  if (busy.value || disposed) return;
  busy.value = true;
  try { await stopRecording(); await reload(); say(''); } finally { busy.value = false; }
}
function onBlur() { void stopRecording(); }
onMounted(async () => {
  const subscriptions: [string, (event: { payload: any }) => void][] = [
    ['settings-opened', () => { void cancel(); }], ['settings-closed', () => { void cancel(); }],
    ['shortcut-captured', event => {
      if (!captureSessionId || event.payload?.sessionId !== captureSessionId || typeof event.payload.shortcut !== 'string') return;
      const binding = draft.value.bindings.find(b => b.action === recording.value);
      if (binding) { binding.shortcut = event.payload.shortcut; void stopRecording(); }
    }],
    ['shortcut-action-error', event => say(String(event.payload))],
  ];
  for (const [event, handler] of subscriptions) { const off = await listen(event, handler); if (disposed) off(); else unlisteners.push(off); }
  if (disposed) return;
  window.addEventListener('blur', onBlur);
  try { await reload(); } finally { busy.value = false; }
});
onUnmounted(() => { disposed = true; reloadGeneration++; void stopRecording(); clearTimeout(timer); unlisteners.forEach(off => off()); window.removeEventListener('blur', onBlur); });
</script>
<style scoped>
.shortcut-workspace { flex: 1; min-height: 0; min-width: 0; display: flex; flex-direction: column; overflow: hidden; }
.setting-row { flex-shrink: 0; min-height: 76px; display: flex; align-items: center; justify-content: space-between; gap: 20px; padding: 16px 0; border-bottom: 1px solid #e1e1e5; }
.shortcut-intro { min-width: 0; }
.shortcut-intro p { font-size: 12px; color: #72727d; line-height: 1.6; margin: 6px 0 0; }
.shortcut-list { flex: 1; overflow-y: auto; overflow-x: hidden; min-height: 0; padding-right: 8px; scrollbar-gutter: stable; overscroll-behavior-y: contain; }
.shortcut-list:focus-visible { outline: 2px solid #d13c86; outline-offset: -2px; }
.shortcut-row { min-height: 76px; box-sizing: border-box; padding: 14px 0; display: flex; align-items: center; gap: 20px; border-bottom: 1px solid #e1e1e5; }
.shortcut-label { flex: 1; min-width: 0; overflow-wrap: anywhere; } strong { font-weight: 500; font-size: 14px; }
.shortcut-label small { display: block; font-size: 12px; color: #72727d; line-height: 1.5; margin-top: 6px; } .shortcut-label small.failed { color: #bf357c; }
.shortcut-input { width: 220px; max-width: 34%; min-width: 150px; height: 34px; flex-shrink: 0; box-sizing: border-box; border: 1px solid #d0d0d7; border-radius: 5px; padding: 7px 9px; font-size: 12px; background: white; cursor: pointer; text-align: center; }
.shortcut-input:focus, .shortcut-input.recording { outline: 1px solid #d13c86; border-color: #d13c86; }
.shortcut-text { flex-shrink: 0; min-width: 60px; min-height: 34px; padding: 4px 0; border: 0; background: none; color: #bf357c; font-size: 12px; cursor: pointer; }
.shortcut-text:hover:not(:disabled) { color: #9d2665; text-decoration: underline; }
button:focus-visible { outline: 2px solid #d13c86; outline-offset: 3px; }
button:disabled { opacity: .45; cursor: default; }
.switch { width: 38px; height: 22px; padding: 2px; border: none; border-radius: 12px; background: #c6c6cc; cursor: pointer; flex: 0 0 auto; }.switch span { display: block; width: 18px; height: 18px; border-radius: 50%; background: white; transition: transform .18s; }.switch.on { background: #d53e8b; }.switch.on span { transform: translateX(16px); }
.shortcut-footer { flex-shrink: 0; min-height: 42px; padding-top: 16px; display: flex; align-items: center; justify-content: space-between; gap: 12px; }.save-message { min-width: 0; font-size: 12px; line-height: 1.5; color: #bf357c; overflow-wrap: anywhere; }.footer-actions { display: flex; flex-shrink: 0; gap: 9px; }.button { min-width: 70px; height: 34px; padding: 0 14px; border-radius: 5px; font-size: 13px; cursor: pointer; }.button.secondary { border: 1px solid #d0d0d5; background: white; color: #5d5d65; }.button.primary { border: 0; background: #d13c86; color: white; }
@media (prefers-reduced-motion: reduce) { .switch span { transition: none; } }
</style>
