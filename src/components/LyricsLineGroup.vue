<template>
  <div class="amdl-lyric-group">
    <div ref="primary" class="amdl-primary-line">
      <LyricsRow :line="line" :end-ms="endMs" :position-ms="positionMs" :auto-wrap="autoWrap" :preview="preview" />
    </div>
    <div v-if="auxiliaryLine" class="amdl-auxiliary-layout" :data-mode="auxiliaryMode" :style="{ '--amdl-auxiliary-font-size': `${auxiliarySize}px` }">
      <LyricsRow :line="auxiliaryLine" :end-ms="endMs" :position-ms="positionMs" :auto-wrap="autoWrap" auxiliary />
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue';
import type { LyricLine, LyricsAuxiliaryMode } from '../types';
import { auxiliaryFontSize, localizedLine } from '../localization';
import LyricsRow from './LyricsRow.vue';

const props = defineProps<{
  line: LyricLine;
  endMs: number;
  positionMs: number;
  auxiliaryMode: LyricsAuxiliaryMode;
  autoWrap: boolean;
  preview: boolean;
}>();
const primary = ref<HTMLElement | null>(null);
const auxiliarySize = ref(24);
const auxiliary = computed(() => props.auxiliaryMode === 'translation'
  ? localizedLine(props.line.translations, true)
  : props.auxiliaryMode === 'pronunciation' ? localizedLine(props.line.pronunciations) : null);
const auxiliaryLine = computed<LyricLine | null>(() => {
  const value = auxiliary.value;
  if (!value) return null;
  const words = props.auxiliaryMode === 'pronunciation' && value.words?.length &&
    value.words.every(word => Number.isFinite(word.begin_ms) && Number.isFinite(word.end_ms) && word.end_ms > word.begin_ms)
    ? value.words : [];
  return { begin_ms: props.line.begin_ms, end_ms: props.line.end_ms, text: value.text, words };
});
let resizeObserver: ResizeObserver | null = null;
let themeObserver: MutationObserver | null = null;
let active = false;
function measureFont() {
  if (!active) return;
  const line = primary.value?.querySelector('.amdl-lyric-line');
  if (line) auxiliarySize.value = auxiliaryFontSize(parseFloat(getComputedStyle(line).fontSize));
}
watch(() => [props.line, props.auxiliaryMode], () => { void nextTick(measureFont); });
onMounted(() => {
  active = true;
  resizeObserver = new ResizeObserver(measureFont);
  if (primary.value) resizeObserver.observe(primary.value);
  const theme = document.querySelector('#amdl-runtime-theme');
  if (theme) { themeObserver = new MutationObserver(measureFont); themeObserver.observe(theme, { subtree: true, characterData: true, childList: true }); }
  measureFont();
});
onUnmounted(() => { active = false; resizeObserver?.disconnect(); themeObserver?.disconnect(); });
</script>

<style scoped>
.amdl-lyric-group { width: 100%; }
.amdl-auxiliary-layout { margin-top: 2px; text-align: center; font-size: var(--amdl-auxiliary-font-size); line-height: 1.25; }
.amdl-auxiliary-layout :deep(.amdl-lyric-line) { font-size: var(--amdl-auxiliary-font-size) !important; line-height: 1.25 !important; text-align: center !important; white-space: pre-wrap; overflow-wrap: anywhere; }
:not(.alternating) > .amdl-lyric-group + .amdl-lyric-group { margin-top: 4px; }
</style>
