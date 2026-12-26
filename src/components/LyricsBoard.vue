<template>
  <div class="amdl-lyrics w-full h-full flex flex-col justify-center items-center bg-transparent select-none px-6 pointer-events-none">
    <!-- 歌词展示 -->
    <div class="amdl-lyrics-stack transition-all duration-300"
         :class="[isPlaying ? 'opacity-100 scale-100' : 'opacity-50 scale-95', { alternating: alternate && displayMode === 'line' }]"
    >
      <template v-if="displayMode !== 'line'">
        <div class="amdl-lyric-line is-active">{{ displayText }}</div>
      </template>
      <template v-else-if="displayLines.length">
        <LyricsLineGroup v-for="row in displayLines" :key="`${row.entry.index}-${row.entry.line.begin_ms}-${row.entry.line.text}`"
          :class="{ 'taskbar-preview': compact && row.preview }"
          :style="alternate ? { gridRow: row.slot + 1 } : undefined"
          :line="row.entry.line" :end-ms="row.entry.end" :preview="row.preview"
          :position-ms="positionMs" :auto-wrap="autoWrap" :auxiliary-mode="auxiliaryMode ?? 'off'" />
      </template>
    </div>

  </div>
</template>

<script setup lang="ts">
import { computed } from 'vue';

import type { LyricsAuxiliaryMode, LyricsDocument, LyricsLoadState } from '../types';
import LyricsLineGroup from './LyricsLineGroup.vue';

const props = withDefaults(defineProps<{
  title: string;
  artist: string;
  isPlaying: boolean;
  positionMs: number;
  durationMs?: number;
  lyrics: LyricsDocument | null;
  lyricsState: LyricsLoadState;
  auxiliaryMode?: LyricsAuxiliaryMode;
  autoWrap?: boolean;
  doubleLine?: boolean;
  compact?: boolean;
}>(), { autoWrap: true, doubleLine: false });

const alternate = computed(() => !props.autoWrap && props.doubleLine && (!props.auxiliaryMode || props.auxiliaryMode === 'off'));

/** 计算当前显示的歌词；逐行歌词在整个显示期间保持高亮。 */
const INTERLUDE_GAP_MS = 8_000;

const timeline = computed(() => {
  const lines = props.lyrics?.lines ?? [];
  const trackEnd = props.durationMs && props.durationMs > 0 ? props.durationMs : props.lyrics?.duration_ms;
  const nextBegins: (number | undefined)[] = [];
  let nextBegin: number | undefined;
  for (let index = lines.length - 1; index >= 0; index--) {
    if (index + 1 < lines.length && lines[index + 1].begin_ms > lines[index].begin_ms) nextBegin = lines[index + 1].begin_ms;
    nextBegins[index] = nextBegin;
  }
  let prefixEnd = 0;
  // 下一句在最后唱完的那句对面预览。重叠时先进入的长句可能比后进入的短句更晚结束。
  let lastEndingIndex = 0;
  let lastEndingSlot = 1;
  const entries = lines.map((line, index) => {
    const wordEnd = line.words.length ? Math.max(...line.words.map((word) => word.end_ms)) : null;
    const end = line.end_ms ?? wordEnd ?? nextBegins[index] ?? trackEnd ?? Infinity;
    const slot = 1 - lastEndingSlot;
    if (end >= prefixEnd) {
      prefixEnd = end;
      lastEndingSlot = slot;
      lastEndingIndex = index;
    }
    return { line, index, slot, end, prefixEnd, lastEndingIndex };
  });
  return entries;
});

const activeLineIndex = computed(() => {
  const lines = props.lyrics?.lines ?? [];
  let left = 0, right = lines.length;
  while (left < right) {
    const middle = Math.floor((left + right) / 2);
    if (lines[middle].begin_ms <= props.positionMs) left = middle + 1;
    else right = middle;
  }
  return left - 1;
});

const currentLines = computed(() => {
  const active = [];
  for (let index = activeLineIndex.value; index >= 0 && timeline.value[index].prefixEnd > props.positionMs; index -= 1) {
    const entry = timeline.value[index];
    if (entry.end > props.positionMs) active.unshift(entry);
    if (active.length === 3) break;
  }
  return active;
});

const displayLines = computed(() => {
  const index = activeLineIndex.value;
  if (index < 0) return [];
  // 短句间隙及尾奏保留上一句，逐字歌词的进度会自然停在全部高亮。
  const held = alternate.value ? timeline.value[index].lastEndingIndex : index;
  let entries = currentLines.value.length ? currentLines.value : [timeline.value[held]];
  // 任务栏固定两行高度，辅助行占用第二行。桌面模式仍允许三句同时演唱。
  if (props.compact) entries = entries.slice(alternate.value ? -2 : -1);
  const rows = entries.map(entry => ({ entry, slot: entry.slot, preview: false }));
  if (!alternate.value) return rows;
  if (rows.length === 3) rows[2].slot = 2;
  if (rows.length > 1 && rows[0].slot === rows[1].slot) rows[1].slot = 1 - rows[0].slot;
  const next = timeline.value[index + 1];
  if (rows.length === 1 && next) rows.push({ entry: next, slot: 1 - rows[0].slot, preview: true });
  return rows.sort((a, b) => a.slot - b.slot);
});

const displayMode = computed<'status' | 'intro' | 'interlude' | 'line'>(() => {
  if (props.lyricsState !== 'loaded' || !props.lyrics?.lines.length) return 'status';
  if (activeLineIndex.value < 0) return 'intro';
  if (currentLines.value.length) return 'line';
  const entry = timeline.value[activeLineIndex.value];
  const next = props.lyrics.lines[activeLineIndex.value + 1];
  const gapStart = alternate.value ? entry.prefixEnd : entry.end;
  if (next && next.begin_ms - gapStart >= INTERLUDE_GAP_MS) return 'interlude';
  return 'line';
});

const displayText = computed(() => {
  if (props.title === '等待播放...' || (!props.title.trim() && !props.artist.trim())) return '等待播放...';
  if (displayMode.value === 'intro') return [props.title, props.artist].filter(Boolean).join(' - ');
  if (displayMode.value === 'interlude') return '● ● ●';
  if (props.lyricsState === 'loading') return '正在搜索歌词...';
  if (props.lyricsState === 'error' || props.lyricsState === 'notFound') return '暂未获取到歌词';
  return '';
});

</script>

<style scoped>
.alternating {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  grid-template-rows: repeat(2, 1fr);
  row-gap: 4px;
  align-items: center;
}
</style>
