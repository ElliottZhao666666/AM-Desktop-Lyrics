<template>
  <div ref="viewport" :class="{ 'single-row': !autoWrap, 'fade-left': offset > 0.5, 'fade-right': overflow - offset > 0.5 }">
    <div ref="content" class="row-content" :style="offset ? { transform: `translateX(${-offset}px)` } : undefined">
      <KaraokeLine v-if="line.words.length" :line="line" :position-ms="preview ? -Infinity : positionMs"
        :single-row="!autoWrap" @measured="geometry = $event" />
      <div v-else class="amdl-lyric-line" :class="{ 'is-active': !preview && !auxiliary }">{{ text }}</div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, ref, shallowRef, watchEffect } from 'vue';
import type { KaraokeGeometry } from '../karaoke';
import type { LyricLine } from '../types';
import { planScroll, scrollOffset } from '../lyrics-scroll';
import KaraokeLine from './KaraokeLine.vue';

const props = defineProps<{
  line: LyricLine;
  endMs: number;
  positionMs: number;
  autoWrap: boolean;
  preview?: boolean;
  auxiliary?: boolean;
}>();

const text = computed(() => props.autoWrap ? props.line.text : props.line.text.replace(/[\r\n]/g, ' '));
const viewport = ref<HTMLElement | null>(null);
const content = ref<HTMLElement | null>(null);
const available = ref(0);
const width = ref(0);
const geometry = shallowRef<KaraokeGeometry | null>(null);
const overflow = computed(() => props.autoWrap ? 0 : Math.max(0, width.value - available.value));
const steps = computed(() => overflow.value > 0.5
  ? planScroll(props.line, props.endMs, available.value, width.value, !!props.auxiliary, geometry.value)
  : []);
const offset = computed(() => props.preview ? 0 : scrollOffset(steps.value, props.positionMs));

// contentRect 是缩放前的布局尺寸，不受暂停时整块面板缩放或水平平移影响。
watchEffect((onCleanup) => {
  const outer = viewport.value, inner = content.value;
  if (props.autoWrap || !outer || !inner) return;
  const observer = new ResizeObserver(entries => {
    for (const entry of entries) {
      if (entry.target === outer) available.value = entry.contentRect.width;
      else width.value = entry.contentRect.width;
    }
  });
  observer.observe(outer);
  observer.observe(inner);
  onCleanup(() => observer.disconnect());
}, { flush: 'post' });
</script>

<style scoped>
.single-row { min-width: 0; }
.single-row .row-content { width: max-content; margin-inline: auto; }
.single-row :deep(.amdl-lyric-line) { white-space: pre !important; }
.fade-left, .fade-right {
  --fade: min(24px, 8%);
  mask-image: linear-gradient(to right, var(--left, black), black var(--fade), black calc(100% - var(--fade)), var(--right, black));
}
.fade-left { --left: transparent; }
.fade-right { --right: transparent; }
</style>
