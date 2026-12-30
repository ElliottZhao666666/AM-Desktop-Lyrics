<template>
  <SettingsView v-if="isSettingsWindow" />
  <UnlockButton v-else-if="isUnlockWindow" />
  <LyricsPoolEditor v-else-if="isLyricsEditorWindow" />
  <div v-else
    class="lyrics-window w-screen h-screen relative overflow-hidden"
    :class="{ 'is-interactive': !isTaskbar && isHovering && !controlsLocked,
      'taskbar-lyrics': isTaskbar && !taskbarPopup, 'taskbar-light': taskbarLight,
      'taskbar-popup': taskbarPopup }"
    :data-block="isTaskbar ? bar.block : undefined" :data-lines="isTaskbar ? bar.lines : undefined"
    @mouseenter="hover(true)"
    @mouseleave="hover(false)"
    @contextmenu.prevent
  >
    <template v-if="!isTaskbar && isHovering && !controlsLocked">
      <div v-for="edge in resizeEdges" :key="edge.direction" class="resize-edge" :class="edge.className" @mousedown.stop.prevent="startResize(edge.direction)" />
    </template>
    <ControlBar
      v-if="!controlsLocked && (!isTaskbar || taskbarPopup)"
      :show="taskbarPopup || isHovering"
      :compact="isTaskbar"
      :title="mediaTitle" 
      :artist="mediaArtist"
      :is-playing="isPlaying"
      :position-ms="positionMs"
      :duration-ms="durationMs"
      :auxiliary-available="availableAuxiliary"
      :auxiliary-mode="auxiliaryMode"
      :follow-pointer="!isTaskbar && followToolbarPointer"
      @prev="onPrev"
      @playPause="onPlayPause"
      @next="onNext"
      @auxiliaryChange="toggleAuxiliary"
      @lyricsEarlier="adjustLyricsOffset(-500)"
      @lyricsLater="adjustLyricsOffset(500)"
      @settings="onSettings"
      @toggleLock="setWindowLocked(true)"
      @close="onHide"
    />
    <LyricsBoard v-if="!taskbarPopup"
      :title="mediaTitle"
      :artist="mediaArtist"
      :is-playing="isPlaying"
      :position-ms="displayPositionMs"
      :duration-ms="durationMs"
      :lyrics="currentLyrics"
      :lyrics-state="lyricsState"
      :auto-wrap="!isTaskbar && lyricsAutoWrap"
      :double-line="isTaskbar ? bar.doubleLine : lyricsDoubleLine"
      :compact="isTaskbar"
      :auxiliary-mode="auxiliaryMode"
    />
  </div>
</template>

<script setup lang="ts">
import { computed, ref, onMounted, onUnmounted } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { ask } from '@tauri-apps/plugin-dialog';
import { relaunch } from '@tauri-apps/plugin-process';
import { check, type Update } from '@tauri-apps/plugin-updater';
import ControlBar from './components/ControlBar.vue';
import LyricsBoard from './components/LyricsBoard.vue';
import SettingsView from './components/SettingsView.vue';
import UnlockButton from './components/UnlockButton.vue';
import LyricsPoolEditor from './components/LyricsPoolEditor.vue';
import type {
  AppSettings,
  LyricsDocument,
  LyricsLayout,
  LyricsAuxiliaryMode,
  LyricsLoadState,
  LyricsSnapshotPayload,
  MediaPositionPayload,
  MediaSnapshotPayload,
  MediaStatePayload,
  RuntimeLyricsTimeOffset,
} from './types';
import { PlaybackClock } from './playback-clock';
import { auxiliaryAvailability, preferredAuxiliaryMode } from './localization';

const currentWindowLabel = getCurrentWindow().label;
const isSettingsWindow = currentWindowLabel === 'settings';
import { defaultTaskbar, type TaskbarConfig } from './taskbar';
const taskbarPopup = currentWindowLabel === 'taskbar-controls';
const isTaskbar = currentWindowLabel === 'taskbar' || taskbarPopup;
const bar = ref(defaultTaskbar());
const systemLight = ref(false);
const taskbarLight = computed(() => bar.value.style === 'system' ? systemLight.value : bar.value.style === 'dark');
function hover(entered: boolean) {
  isHovering.value = entered;
  if (isTaskbar && !controlsLocked.value) void invoke('taskbar_view', { action: entered ? 'enter' : 'leave' });
}
function onTaskbarKey(event: KeyboardEvent) {
  if (event.key === 'Escape' && isTaskbar) void invoke('taskbar_view', { action: 'close' });
}
let unlistenBarConfig: UnlistenFn | null = null;
const isUnlockWindow = currentWindowLabel === 'unlock';
const isLyricsEditorWindow = currentWindowLabel.startsWith('lyrics-editor');

// ==========================================
// 响应式状态
// ==========================================
const isHovering = ref(false);
const mediaTitle = ref('等待 Apple Music 播放...');
const mediaArtist = ref('');
let mediaAlbum: string | null = null;
let currentTrackRevision = -1;
let lastMediaRevision = -1;
let lastPositionRevision = -1;
let lastTimelineRevision: number | null = null;
let lastLyricsRevision = -1;
const playbackClock = new PlaybackClock();
const isPlaying = ref(false);
const positionMs = ref(0);
const durationMs = ref(0);
const lyricsTimeOffsetMs = ref(0);
let lyricsTimeOffsetRevision = -1;
const currentLyrics = ref<LyricsDocument | null>(null);
const auxiliaryPreference = ref<LyricsAuxiliaryMode>('off');
const followToolbarPointer = ref(true);
const lyricsAutoWrap = ref(true);
const lyricsDoubleLine = ref(false);
const availableAuxiliary = computed(() => auxiliaryAvailability(currentLyrics.value));
// null 使用通用设置，off 是用户本次运行明确选了关闭。
const auxiliaryOverride = ref<LyricsAuxiliaryMode | null>(null);
let auxiliaryEdited = false;
let saveAuxiliary = Promise.resolve();
const auxiliaryMode = computed<LyricsAuxiliaryMode>(() => {
  const selected = auxiliaryOverride.value;
  if (selected === null) return preferredAuxiliaryMode(auxiliaryPreference.value, availableAuxiliary.value);
  return selected !== 'off' && availableAuxiliary.value[selected] ? selected : 'off';
});
const lyricsState = ref<LyricsLoadState>('loading');
const controlsLocked = ref(false);

// 事件注销句柄
let unlistenMediaState: UnlistenFn | null = null;
let unlistenMediaPosition: UnlistenFn | null = null;
let unlistenLyricsUpdate: UnlistenFn | null = null;
let animationFrameId: number | null = null;
let unlistenLockState: UnlistenFn | null = null;
let unlistenSettings: UnlistenFn | null = null;
let unlistenLayout: UnlistenFn | null = null;
let unlistenLyricsTimeOffset: UnlistenFn | null = null;
let unlistenAuxiliaryToggle: UnlistenFn | null = null;
let unlistenAuxiliaryChanged: UnlistenFn | null = null;
let unlistenTaskbar: UnlistenFn | null = null;
const displayPositionMs = computed(() => {
  const adjusted = positionMs.value - lyricsTimeOffsetMs.value;
  return Math.max(0, durationMs.value > 0 ? Math.min(adjusted, durationMs.value) : adjusted);
});
type ResizeDirection = 'East' | 'North' | 'NorthEast' | 'NorthWest' | 'South' | 'SouthEast' | 'SouthWest' | 'West';
const resizeEdges: Array<{ direction: ResizeDirection; className: string }> = [
  { direction: 'North', className: 'resize-north' },
  { direction: 'South', className: 'resize-south' },
  { direction: 'West', className: 'resize-west' },
  { direction: 'East', className: 'resize-east' },
  { direction: 'NorthWest', className: 'resize-north-west' },
  { direction: 'NorthEast', className: 'resize-north-east' },
  { direction: 'SouthWest', className: 'resize-south-west' },
  { direction: 'SouthEast', className: 'resize-south-east' },
];

async function checkForStartupUpdate() {
  let update: Update | null = null;
  try {
    update = await check({ timeout: 15000 });
    if (!update) return;
    const releaseNotes = update.body?.trim() || '暂无更新日志';
    const confirmed = await ask(
      `发现新版本 ${update.version}\n\n${releaseNotes}\n\n是否立即下载并安装？`,
      { title: 'AMDL 更新', kind: 'info' },
    );
    if (!confirmed) return;
    await update.downloadAndInstall();
    await relaunch();
  } catch {
    // 启动检查静默失败，不显示错误弹窗。
  } finally {
    await update?.close().catch(() => {});
  }
}

function applyTheme(css: string) {
  let style = document.querySelector<HTMLStyleElement>('#amdl-runtime-theme');
  if (!style) {
    style = document.createElement('style');
    style.id = 'amdl-runtime-theme';
    document.head.appendChild(style);
  }
  style.textContent = css;
}

function toggleAuxiliary(requested: Exclude<LyricsAuxiliaryMode, 'off'>) {
  if (!availableAuxiliary.value[requested]) return;
  const mode = auxiliaryMode.value === requested ? 'off' : requested;
  auxiliaryEdited = true;
  auxiliaryOverride.value = mode;
  saveAuxiliary = saveAuxiliary
    .then(() => invoke<void>('set_runtime_lyrics_auxiliary', { mode }))
    .catch(error => console.error('保存本次运行的歌词辅助显示状态失败', error));
}

function applyLayout(settings: LyricsLayout) {
  lyricsAutoWrap.value = settings.lyricsAutoWrap !== false;
  lyricsDoubleLine.value = !lyricsAutoWrap.value && !!settings.lyricsDoubleLine;
}

function applySettings(settings: AppSettings) {
  applyLayout(settings);
  if (!isTaskbar) applyTheme(settings.themeCss);
  const preference = settings.lyricsAuxiliaryPreference === 'translation' || settings.lyricsAuxiliaryPreference === 'pronunciation'
    ? settings.lyricsAuxiliaryPreference : 'off';
  auxiliaryPreference.value = preference;
  followToolbarPointer.value = settings.followToolbarPointer !== false;
}

function applyLyricsTimeOffset(payload: RuntimeLyricsTimeOffset) {
  if (payload.revision < lyricsTimeOffsetRevision) return;
  lyricsTimeOffsetRevision = payload.revision;
  lyricsTimeOffsetMs.value = payload.offsetMs;
}

function applyAuthoritativePosition(payload: MediaPositionPayload) {
  if (payload.track_revision !== currentTrackRevision || payload.revision <= lastPositionRevision || payload.revision < lastMediaRevision) return;
  lastPositionRevision = payload.revision;
  const now = performance.now();
  durationMs.value = payload.duration_ms;
  // Rust 的位置是在发出事件时估算的，补偿 IPC 排队时间；逐帧推进仍用 performance.now。
  const age = payload.sampled_at_ms ? Math.max(0, Date.now() - payload.sampled_at_ms) : 0;
  const rate = Number.isFinite(payload.playback_rate) ? payload.playback_rate : 1;
  const reanchor = payload.discontinuity || (payload.timeline_revision !== undefined && payload.timeline_revision !== lastTimelineRevision);
  if (payload.timeline_revision !== undefined) lastTimelineRevision = payload.timeline_revision;
  positionMs.value = playbackClock.sync(payload.position_ms + (isPlaying.value ? age * rate : 0), payload.duration_ms, rate, now, reanchor);
}

function updateInterpolatedPosition(now: number) {
  if (isPlaying.value) positionMs.value = playbackClock.tick(now);
  animationFrameId = requestAnimationFrame(updateInterpolatedPosition);
}

// ==========================================
// 媒体状态事件载荷类型定义
// ==========================================
function clearLyricsForTrackChange(now: number) {
  currentLyrics.value = null;
  lyricsState.value = 'loading';
  positionMs.value = 0;
  durationMs.value = 0;
  playbackClock.reset(now);
  lastTimelineRevision = null;
}

function applyMediaState(payload: MediaStatePayload) {
  if (payload.revision < lastMediaRevision || payload.track_revision < currentTrackRevision) return;
  lastMediaRevision = payload.revision;
  const trackChanged = payload.track_revision !== currentTrackRevision || payload.track.title !== mediaTitle.value || payload.track.artist !== mediaArtist.value || payload.track.album !== mediaAlbum;
  const nextIsPlaying = payload.playback_state === 'Playing';
  const now = performance.now();
  if (trackChanged) {
    // 先同步清空上一首歌词，再发布新曲目信息，避免请求期间脏读。
    clearLyricsForTrackChange(now);
  }
  playbackClock.setPlaying(nextIsPlaying, now);
  if (!trackChanged) positionMs.value = playbackClock.tick(now);

  mediaTitle.value = payload.track.title;
  mediaArtist.value = payload.track.artist;
  mediaAlbum = payload.track.album;
  currentTrackRevision = payload.track_revision;
  isPlaying.value = nextIsPlaying;
}

function applyLyricsSnapshot(payload: LyricsSnapshotPayload) {
  if (payload.track_revision !== currentTrackRevision || payload.revision < lastLyricsRevision) return;
  lastLyricsRevision = payload.revision;
  currentLyrics.value = payload.document;
  lyricsState.value = payload.status?.state ?? 'loading';
}

// ==========================================
// 生命周期
// ==========================================
onMounted(async () => {
  if (currentWindowLabel === 'main') void checkForStartupUpdate();
  if (isSettingsWindow || isUnlockWindow || isLyricsEditorWindow) return;
  if (isTaskbar) {
    window.addEventListener('keydown', onTaskbarKey);
    unlistenTaskbar = await listen<boolean>('taskbar-layout', event => { systemLight.value = event.payload; });
    unlistenBarConfig = await listen<TaskbarConfig>('taskbar-config', event => { bar.value = event.payload; });
    const status = await invoke<[TaskbarConfig, unknown]>('taskbar_status');
    if (status) bar.value = status[0];
  }
  unlistenAuxiliaryChanged = await listen<LyricsAuxiliaryMode>('lyrics-auxiliary-changed', ({ payload }) => {
    auxiliaryEdited = true;
    auxiliaryOverride.value = payload;
  });
  unlistenAuxiliaryToggle = await listen<Exclude<LyricsAuxiliaryMode, 'off'>>('lyrics-auxiliary-toggle', event => {
    if (event.payload === 'translation' || event.payload === 'pronunciation') toggleAuxiliary(event.payload);
  });

  unlistenLockState = await listen<boolean>('lock-state-changed', (event) => {
    controlsLocked.value = event.payload;
    if (event.payload) isHovering.value = false;
  });
  try {
    controlsLocked.value = await invoke<boolean>('get_lock_state');
  } catch (error) {
    console.error('get_lock_state failed:', error);
  }

  unlistenLyricsTimeOffset = await listen<RuntimeLyricsTimeOffset>('lyrics-time-offset-changed', (event) => {
    applyLyricsTimeOffset(event.payload);
  });
  let receivedSettingsEvent = false;
  unlistenLayout = await listen<LyricsLayout>('lyrics-layout-preview', event => applyLayout(event.payload));
  unlistenSettings = await listen<AppSettings>('settings-changed', (event) => {
    receivedSettingsEvent = true;
    applySettings(event.payload);
  });
  const [settingsResult, offsetResult, auxiliaryResult] = await Promise.allSettled([
    invoke<AppSettings>('get_settings'),
    invoke<RuntimeLyricsTimeOffset>('get_runtime_lyrics_time_offset'),
    invoke<LyricsAuxiliaryMode | null>('get_runtime_lyrics_auxiliary'),
  ]);
  if (settingsResult.status === 'fulfilled') {
    if (!receivedSettingsEvent) applySettings(settingsResult.value);
    // 偏移命令失败时仍能使用持久化值，不让主题或可选设置阻断恢复。
    if (offsetResult.status === 'rejected' && lyricsTimeOffsetRevision < 0) lyricsTimeOffsetMs.value = settingsResult.value.lyricsTimeOffsetMs;
  } else console.error('get_settings failed:', settingsResult.reason);
  if (offsetResult.status === 'fulfilled') applyLyricsTimeOffset(offsetResult.value);
  else console.error('get_runtime_lyrics_time_offset failed:', offsetResult.reason);
  if (auxiliaryResult.status === 'fulfilled' && !auxiliaryEdited) {
    auxiliaryOverride.value = auxiliaryResult.value ?? null;
  }

  // 监听 Rust 端广播的媒体状态变更事件
  unlistenMediaState = await listen<MediaStatePayload>('media-state-changed', (event) => {
    console.log('[IPC] media-state-changed:', event.payload);
    applyMediaState(event.payload);
  });

  // 监听 Rust 端广播的播放进度变更事件
  unlistenMediaPosition = await listen<MediaPositionPayload>('media-position-changed', (event) => {
    applyAuthoritativePosition(event.payload);
  });

  // 监听歌词加载完成事件
  unlistenLyricsUpdate = await listen<LyricsSnapshotPayload>('lyrics-updated', (event) => applyLyricsSnapshot(event.payload));
  // 监听全部就绪后主动读取一次快照，补回 WebView 挂载前可能错过的事件。
  try {
    const snapshot = await invoke<MediaSnapshotPayload>('get_media_snapshot');
    applyMediaState(snapshot.media);
    applyAuthoritativePosition(snapshot.position);
    applyLyricsSnapshot(snapshot.lyrics);
  } catch (error) {
    console.error('get_media_snapshot failed:', error);
  }

  animationFrameId = requestAnimationFrame(updateInterpolatedPosition);
  if (isTaskbar) await invoke('taskbar_view', { action: 'ready' });
});

onUnmounted(() => {
  unlistenMediaState?.();
  unlistenMediaPosition?.();
  unlistenLyricsUpdate?.();
  unlistenLockState?.();
  unlistenSettings?.();
  unlistenLayout?.();
  unlistenLyricsTimeOffset?.();
  unlistenAuxiliaryToggle?.();
  unlistenAuxiliaryChanged?.();
  unlistenTaskbar?.();
  unlistenBarConfig?.();
  if (isTaskbar) window.removeEventListener('keydown', onTaskbarKey);
  if (animationFrameId !== null) cancelAnimationFrame(animationFrameId);
});

async function startResize(direction: ResizeDirection) {
  try {
    await getCurrentWindow().startResizeDragging(direction);
  } catch (error) {
    console.error('window resize failed:', error);
  }
}

async function adjustLyricsOffset(deltaMs: number) {
  try {
    applyLyricsTimeOffset(await invoke<RuntimeLyricsTimeOffset>('adjust_runtime_lyrics_time_offset', { deltaMs }));
  } catch (error) {
    console.error('adjust_runtime_lyrics_time_offset failed:', error);
  }
}

async function setWindowLocked(locked: boolean) {
  try {
    controlsLocked.value = await invoke<boolean>('set_window_locked', { locked });
  } catch (error) {
    console.error('set_window_locked failed:', error);
  }
}

// ==========================================
// 控制按钮事件处理
// ==========================================
const onPrev = async () => {
  console.log('[CMD] prev_track');
  try {
    await invoke('prev_track');
  } catch (e) {
    console.error('prev_track failed:', e);
  }
};

const onPlayPause = async () => {
  console.log('[CMD] play_pause');
  try {
    await invoke('play_pause');
  } catch (e) {
    console.error('play_pause failed:', e);
  }
};

const onNext = async () => {
  console.log('[CMD] next_track');
  try {
    await invoke('next_track');
  } catch (e) {
    console.error('next_track failed:', e);
  }
};

const onSettings = async () => {
  console.log('[UI] Settings requested');
  try { await invoke('open_settings'); } catch (error) { console.error('open_settings failed:', error); }
};

const onHide = async () => {
  console.log('[UI] Hide lyrics window');
  await invoke('hide_lyrics');
};
</script>

<style scoped>
.lyrics-window {
  background: transparent;
  transition: background-color 160ms ease;
}

.lyrics-window.is-interactive {
  background: rgb(0 0 0 / 10%);
}

/* 任务栏独立于桌面主题。微量底色使透明 WebView 的字间区域也可点击。 */
.taskbar-lyrics {
  --primary: #fff;
  --secondary: rgb(235 235 235 / 63%);
  background: rgb(128 128 128 / 1%);
}
.taskbar-light { --primary: #1b1b1b; --secondary: rgb(45 45 45 / 62%); }
.taskbar-lyrics:hover { background: rgb(128 128 128 / 12%); border-radius: 5px; }
.taskbar-lyrics :deep(.amdl-lyrics) {
  padding: 0 5px;
  font: 400 min(13px, 35vh)/1.25 "Segoe UI Variable Text", "Segoe UI Variable", "Segoe UI", "Microsoft YaHei UI", system-ui, sans-serif;
  text-align: center;
}
.taskbar-lyrics[data-block="left"] :deep(.amdl-lyrics) { align-items: flex-start; }
.taskbar-lyrics[data-block="right"] :deep(.amdl-lyrics) { align-items: flex-end; }
.taskbar-lyrics[data-lines="left"] :deep(.single-row .row-content) { margin-left: 0; }
.taskbar-lyrics[data-lines="right"] :deep(.single-row .row-content) { margin-right: 0; }
.taskbar-lyrics :deep(.amdl-lyrics-stack) { width: fit-content; max-width: 100%; transition: none; row-gap: 1px; opacity: 1; transform: none; }
/* 按窗口实际逻辑高度适配小任务栏，同步覆盖不同 DPI 的显示器。 */
@media (max-height: 42px) {
  .taskbar-lyrics :deep(.amdl-lyrics-stack) { row-gap: 0; }
  .taskbar-lyrics :deep(.amdl-lyrics) { line-height: 1.16; }
}
.taskbar-lyrics :deep(.amdl-lyrics-stack > .amdl-lyric-line) {
  white-space: nowrap; text-overflow: ellipsis; overflow: hidden;
}
.taskbar-lyrics :deep(.amdl-lyric-line) { color: var(--secondary); }
.taskbar-lyrics :deep(.amdl-lyric-line.is-active) { color: var(--primary); font-weight: 700; }
/* 两层字形必须等宽，尚未唱到的字与已唱部分共用粗体轮廓。 */
.taskbar-lyrics :deep(.amdl-karaoke-glyphs) { font-weight: 700; }
.taskbar-lyrics :deep(.taskbar-preview .amdl-karaoke-glyphs) { font-weight: 400; }
.taskbar-popup { background: #212126; border-radius: 7px; }
.taskbar-popup :deep(.amdl-progress-fill) { background: #f66d9d; }

.resize-edge {
  position: absolute;
  z-index: 100;
}

.resize-north,
.resize-south {
  right: 8px;
  left: 8px;
  height: 6px;
}

.resize-west,
.resize-east {
  top: 8px;
  bottom: 8px;
  width: 6px;
}

.resize-north { top: 0; cursor: n-resize; }
.resize-south { bottom: 0; cursor: s-resize; }
.resize-west { left: 0; cursor: w-resize; }
.resize-east { right: 0; cursor: e-resize; }

.resize-north-west,
.resize-north-east,
.resize-south-west,
.resize-south-east {
  width: 10px;
  height: 10px;
}

.resize-north-west { top: 0; left: 0; cursor: nw-resize; }
.resize-north-east { top: 0; right: 0; cursor: ne-resize; }
.resize-south-west { bottom: 0; left: 0; cursor: sw-resize; }
.resize-south-east { right: 0; bottom: 0; cursor: se-resize; }
</style>
