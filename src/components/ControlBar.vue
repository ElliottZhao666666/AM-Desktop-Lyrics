<template>
  <div
    class="absolute top-0 left-0 z-50 flex w-full flex-col bg-black/60 shadow-lg backdrop-blur-md transition-all duration-300"
    :class="show ? 'translate-y-0 opacity-100 pointer-events-auto' : '-translate-y-2 opacity-0 pointer-events-none'"
    @mousedown="startWindowDrag"
    @pointerdown.capture="stopFollowing"
    @pointermove="checkPointer"
    @click.capture="rememberButton"
  >
    <div class="flex min-h-10 items-center justify-between gap-3 px-3 py-1">
      <div ref="trackViewport" class="min-w-0 flex-1 overflow-hidden whitespace-nowrap text-sm text-white">
        <div ref="trackText" class="inline-block" :style="trackTextStyle">
          <template v-if="title && artist"><strong class="font-bold">{{ title }}</strong><span class="text-white/70"> — {{ artist }}</span></template>
          <template v-else-if="title"><strong class="font-bold">{{ title }}</strong></template>
          <template v-else>等待播放...</template>
        </div>
      </div>
      <div ref="controls" class="flex flex-shrink-0 items-center gap-1 text-white">
        <span class="w-10 text-right text-xs tabular-nums text-white/60">{{ formatTime(positionMs) }}</span>
        <span class="mx-1 h-3 w-px bg-white/25" aria-hidden="true" />
        <span class="w-10 text-left text-xs tabular-nums text-white/60">{{ formatTime(durationMs) }}</span>
        <span class="mx-1 h-4 w-px bg-white/25" aria-hidden="true" />
        <button data-toolbar-button="prev" class="flex h-7 w-7 items-center justify-center transition-colors hover:text-pink-400 active:scale-90" @mousedown.stop @click="emit('prev')" :title="hint('prevTrack', '上一曲')"><SkipBack :size="16" /></button>
        <button data-toolbar-button="playPause" class="flex h-7 w-7 items-center justify-center transition-colors hover:text-pink-400 active:scale-90" @mousedown.stop @click="emit('playPause')" :title="hint('playPause', '播放/暂停')"><Pause v-if="isPlaying" :size="17" /><Play v-else :size="17" /></button>
        <button data-toolbar-button="next" class="flex h-7 w-7 items-center justify-center transition-colors hover:text-pink-400 active:scale-90" @mousedown.stop @click="emit('next')" :title="hint('nextTrack', '下一曲')"><SkipForward :size="16" /></button>
        <LyricsAuxiliaryToggle v-if="auxiliaryAvailable?.translation || auxiliaryAvailable?.pronunciation" :translation="!!auxiliaryAvailable?.translation" :pronunciation="!!auxiliaryAvailable?.pronunciation" :mode="auxiliaryMode ?? 'off'" @change="emit('auxiliaryChange', $event)" />
        <span class="mx-1 h-4 w-px bg-white/25" aria-hidden="true" />
        <button data-toolbar-button="lyricsEarlier" class="flex h-7 w-7 items-center justify-center transition-colors hover:text-pink-400 active:scale-90" @mousedown.stop @click="emit('lyricsEarlier')" :title="hint('lyricsEarlier', '歌词提前 500ms')"><ArrowLeft :size="16" /></button>
        <button data-toolbar-button="lyricsLater" class="flex h-7 w-7 items-center justify-center transition-colors hover:text-pink-400 active:scale-90" @mousedown.stop @click="emit('lyricsLater')" :title="hint('lyricsLater', '歌词延后 500ms')"><ArrowRight :size="16" /></button>
        <span class="mx-1 h-4 w-px bg-white/25" aria-hidden="true" />
        <button data-toolbar-button="lock" class="flex h-7 w-7 items-center justify-center transition-colors hover:text-pink-400 active:scale-90" @mousedown.stop @click="emit('toggleLock')" :title="hint('toggleLock', '锁定并启用鼠标穿透')"><Unlock :size="15" /></button>
        <button data-toolbar-button="settings" class="flex h-7 w-7 items-center justify-center text-white/70 transition-colors hover:text-white active:scale-90" @mousedown.stop @click="emit('settings')" :title="hint('openSettings', '设置')"><Settings :size="16" /></button>
        <button data-toolbar-button="close" class="flex h-7 w-7 items-center justify-center transition-colors hover:text-red-400 active:scale-90" @mousedown.stop @click="emit('close')" :title="hint('toggleVisibility', '隐藏歌词面板')"><X :size="17" /></button>
      </div>
    </div>
    <div class="h-0.5 w-full bg-white/15" aria-hidden="true">
      <div class="amdl-progress-fill h-full transition-[width] duration-300 ease-linear" :style="{ width: `${progressPercent}%` }"></div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { useShortcuts } from '../shortcuts';
const { hint } = useShortcuts();
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { ArrowLeft, ArrowRight, Pause, Play, Settings, SkipBack, SkipForward, Unlock, X } from '@lucide/vue';
import LyricsAuxiliaryToggle from './LyricsAuxiliaryToggle.vue';
import type { AuxiliaryAvailability } from '../localization';
import type { LyricsAuxiliaryMode } from '../types';

const props = defineProps<{
  compact?: boolean;
  show: boolean;
  title: string;
  artist: string;
  isPlaying: boolean;
  positionMs: number;
  durationMs: number;
  auxiliaryAvailable?: AuxiliaryAvailability;
  auxiliaryMode?: LyricsAuxiliaryMode;
  followPointer?: boolean;
}>();
const emit = defineEmits(['prev', 'playPause', 'next', 'lyricsEarlier', 'lyricsLater', 'toggleLock', 'settings', 'close', 'auxiliaryChange']);
const progressPercent = computed(() => props.durationMs > 0 ? Math.min(props.positionMs / props.durationMs * 100, 100) : 0);
const trackViewport = ref<HTMLElement | null>(null);
const trackText = ref<HTMLElement | null>(null);
const controls = ref<HTMLElement | null>(null);
const trackOverflow = ref(0);
const trackTextStyle = computed(() => trackOverflow.value > 0 ? {
  '--track-overflow': `-${trackOverflow.value}px`,
  animation: 'track-marquee 10s ease-in-out infinite',
} : undefined);
let resizeObserver: ResizeObserver | null = null;
type Point = { x: number; y: number };
type FollowedButton = { button: HTMLButtonElement; center: Point; pointer: Point; destination?: Point };
let followed: FollowedButton | null = null;

function centerOf(button: HTMLButtonElement): Point {
  const rect = button.getBoundingClientRect();
  return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
}

function stopFollowing() {
  followed = null;
}

function rememberButton(event: MouseEvent) {
  stopFollowing();
  if (!props.show || !props.followPointer || !event.isTrusted || event.detail === 0) return;
  if (event instanceof PointerEvent && event.pointerType !== 'mouse') return;
  const button = (event.target as Element | null)?.closest<HTMLButtonElement>('button[data-toolbar-button]');
  if (!button || button.disabled) return;
  followed = { button, center: centerOf(button), pointer: { x: event.clientX, y: event.clientY } };
}

function checkPointer(event: PointerEvent) {
  if (!followed || followed.destination) return;
  if (Math.abs(event.clientX - followed.pointer.x) > 4 || Math.abs(event.clientY - followed.pointer.y) > 4) {
    stopFollowing();
  }
}

async function followMovedButton() {
  const anchor = followed;
  if (!anchor || anchor.destination) return;
  if (!anchor.button.isConnected || anchor.button.disabled) {
    stopFollowing();
    return;
  }
  const target = centerOf(anchor.button);
  if (Math.abs(target.x - anchor.center.x) < 1 && Math.abs(target.y - anchor.center.y) < 1) return;
  if (!anchor.button.contains(document.elementFromPoint(target.x, target.y))) {
    stopFollowing();
    return;
  }
  const scale = window.devicePixelRatio;
  const toPhysical = (point: Point) => ({ x: Math.round(point.x * scale), y: Math.round(point.y * scale) });
  anchor.destination = target;
  const moved = await invoke<boolean>('follow_toolbar_pointer', {
    expected: toPhysical(anchor.pointer),
    target: toPhysical(target),
  }).catch(error => {
    console.error('鼠标指针跟随失败', error);
    return false;
  });
  if (followed !== anchor) return;
  if (!moved) {
    stopFollowing();
    return;
  }
  anchor.center = anchor.pointer = target;
  anchor.destination = undefined;
  // 一次原生移动期间，歌词加载可能引发下一次布局变化。
  void followMovedButton();
}

function measureTrackText() {
  trackOverflow.value = Math.max(0, (trackText.value?.scrollWidth ?? 0) - (trackViewport.value?.clientWidth ?? 0));
}

onMounted(() => {
  resizeObserver = new ResizeObserver(() => {
    measureTrackText();
    void followMovedButton();
  });
  if (trackViewport.value) resizeObserver.observe(trackViewport.value);
  if (trackText.value) resizeObserver.observe(trackText.value);
  if (controls.value) resizeObserver.observe(controls.value);
  window.addEventListener('blur', stopFollowing);
  measureTrackText();
});
onBeforeUnmount(() => {
  stopFollowing();
  resizeObserver?.disconnect();
  window.removeEventListener('blur', stopFollowing);
});
watch(() => props.show && props.followPointer, enabled => {
  if (!enabled) stopFollowing();
}, { flush: 'sync' });
watch(() => [props.auxiliaryAvailable?.translation, props.auxiliaryAvailable?.pronunciation], followMovedButton, { flush: 'post' });
watch(() => [props.title, props.artist], () => nextTick(measureTrackText));
function formatTime(ms: number): string {
  const totalSeconds = Math.floor(ms / 1000);
  return `${Math.floor(totalSeconds / 60)}:${(totalSeconds % 60).toString().padStart(2, '0')}`;
}
async function startWindowDrag(event: MouseEvent) {
  if (props.compact || event.button !== 0) return;
  try {
    await getCurrentWindow().startDragging();
  } catch (error) {
    console.error('window drag failed:', error);
  }
}
</script>

<style scoped>
@keyframes track-marquee {
  0%, 25% { transform: translateX(0); }
  45%, 70% { transform: translateX(var(--track-overflow)); }
  90%, 100% { transform: translateX(0); }
}
</style>
