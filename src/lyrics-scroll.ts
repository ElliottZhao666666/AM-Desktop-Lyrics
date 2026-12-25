import type { KaraokeGeometry } from './karaoke';
import type { LyricLine } from './types';

interface ScrollStep {
  from: number;
  to: number;
  start: number;
  duration: number;
}

// 将高亮前沿的像素位置反查为播放时间。使用与高亮遮罩相同的字形宽度，
// 即使词长、语速不均，或一个词分成多个字形区域，也不需要每帧读 DOM。
function crossingTime(line: LyricLine, geometry: KaraokeGeometry, x: number) {
  let first = Infinity;
  line.words.forEach((word, index) => {
    const rects = geometry.words[index] ?? [];
    const width = rects.reduce((sum, rect) => sum + rect.width, 0);
    if (!width) return;
    let before = 0;
    for (const rect of rects) {
      if (rect.x + rect.width >= x) {
        const progress = (before + Math.max(0, x - rect.x)) / width;
        first = Math.min(first, word.begin_ms + progress * (word.end_ms - word.begin_ms));
        break;
      }
      before += rect.width;
    }
  });
  return first;
}

export function planScroll(
  line: LyricLine, end: number, viewport: number, width: number,
  auxiliary: boolean, geometry: KaraokeGeometry | null,
): ScrollStep[] {
  const overflow = width - viewport;
  if (viewport <= 0 || overflow <= 0.5) return [];
  const timed = !auxiliary && line.words.length > 0;
  if (timed && !geometry) return [];
  const duration = Number.isFinite(end) ? Math.max(1, end - line.begin_ms) : 5000;
  const steps: ScrollStep[] = [];
  // 普通溢出一次到尾。长句每步移动 45%，让 70% 处的高亮回到约 25%。
  let from = 0;
  while (from < overflow) {
    const to = overflow - from <= viewport * 0.6 ? overflow : from + viewport * 0.45;
    steps.push({ from, to, start: 0, duration: 0 });
    from = to;
  }
  const delay = duration >= 4000 ? (auxiliary ? 3200 : 2800) : duration * (auxiliary ? 0.75 : 0.65);
  for (const [index, step] of steps.entries()) {
    // 逐行长句将阅读时间分摊给各段，给末段留出停留时间。
    const fallback = line.begin_ms + (steps.length === 1 ? delay
      : duration * (index + (auxiliary ? 1.15 : 1)) / (steps.length + 0.85));
    const at = timed && geometry ? crossingTime(line, geometry, step.from + viewport * 0.7) : Infinity;
    step.start = Number.isFinite(at) ? Math.max(line.begin_ms, at) : fallback;
  }
  for (const [index, step] of steps.entries()) {
    const until = steps[index + 1]?.start ?? (line.begin_ms + duration);
    step.duration = Math.max(1, Math.min(auxiliary ? 700 : 500, (until - step.start) * 0.85));
  }
  return steps;
}

// 直接从播放时间求位移，暂停、跳转、改变字号时无需重播动画或维护计时器。
export function scrollOffset(steps: ScrollStep[], position: number) {
  for (let index = steps.length - 1; index >= 0; index--) {
    const step = steps[index];
    if (position < step.start) continue;
    const t = Math.min(1, (position - step.start) / step.duration);
    return step.from + (step.to - step.from) * (1 - (1 - t) ** 3);
  }
  return 0;
}
