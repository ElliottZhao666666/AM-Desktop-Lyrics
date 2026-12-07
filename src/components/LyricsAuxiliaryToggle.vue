<template>
  <div class="auxiliary-toggle" @mousedown.stop>
    <button v-if="translation" type="button" data-toolbar-button="translation" class="auxiliary-button" :class="{ enabled: mode === 'translation' }" aria-label="歌词翻译" :aria-pressed="mode === 'translation'" :title="hint('toggleTranslation', '翻译')" @click="emit('change', 'translation')"><Languages :size="16" /></button>
    <button v-if="pronunciation" type="button" data-toolbar-button="pronunciation" class="auxiliary-button" :class="{ enabled: mode === 'pronunciation' }" aria-label="歌词注音" :aria-pressed="mode === 'pronunciation'" :title="hint('togglePronunciation', '注音')" @click="emit('change', 'pronunciation')"><Speech :size="16" /></button>
  </div>
</template>
<script setup lang="ts">
import { Languages, Speech } from '@lucide/vue';
import { useShortcuts } from '../shortcuts';
import type { LyricsAuxiliaryMode } from '../types';
defineProps<{ translation: boolean; pronunciation: boolean; mode: LyricsAuxiliaryMode }>();
const emit = defineEmits<{ change: [mode: Exclude<LyricsAuxiliaryMode, 'off'>] }>();
const { hint } = useShortcuts();
</script>
<style scoped>
.auxiliary-toggle { display: flex; flex: 0 0 auto; gap: 4px; }
.auxiliary-button { display: flex; align-items: center; justify-content: center; width: 28px; height: 28px; padding: 0; border: 0; border-radius: 4px; background: transparent; color: inherit; cursor: pointer; transition: color .15s, background-color .15s; }
.auxiliary-button:hover { background: #ffffff20; color: #bfdbfe; }
.auxiliary-button.enabled { color: #f472b6; }
.auxiliary-button:focus-visible { outline: 2px solid #f472b6; outline-offset: -2px; border-radius: 4px; }
</style>
