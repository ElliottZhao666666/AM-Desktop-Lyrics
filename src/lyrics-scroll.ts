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
function crossingTime(line: LyricLine, geometry: KaraokeGeometry, x: number, skip?: Set<number>) {
  let first = Infinity;
  line.words.forEach((word, index) => {
    if (skip?.has(index)) return;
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

// 时间轴没有独立声部标记。仅将与主句重叠的首尾括号组视为和声，
// 以拼接后的字符区间匹配，兼容括号单独成词或附在首尾字上。
function harmonyParts(line: LyricLine) {
  const text = line.words.map(w => w.text).join('');
  const head = text.match(/^\s*[(（][^()（）]+[)）]\s*/u)?.[0].length ?? 0;
  const tail = text.match(/\s*[(（][^()（）]+[)）]\s*$/u)?.index ?? text.length;
  if ((!head && tail === text.length) || head >= tail) return;
  const groups = [[], [], []] as number[][];
  let offset = 0;
  line.words.forEach((word, i) => {
    const start = offset;
    offset += word.text.length;
    groups[offset <= head ? 0 : start >= tail ? 2 : 1].push(i);
  });
  const [before, main, after] = groups;
  if (!main.length) return;
  const begin = (ids: number[]) => Math.min(...ids.map(i => line.words[i].begin_ms));
  const end = (ids: number[]) => Math.max(...ids.map(i => line.words[i].end_ms));
  const overlapping = [before, after].filter(ids => begin(ids) < end(main) && end(ids) > begin(main));
  if (!overlapping.length) return;
  const skip = new Set(overlapping.flat());
  const lead = line.words.map((_, i) => i).filter(i => !skip.has(i));
  return { skip, end: end(lead) };
}

function timedScroll(line: LyricLine, geometry: KaraokeGeometry, viewport: number, overflow: number, end: number) {
  const harmony = harmonyParts(line);
  const steps: ScrollStep[] = [];
  const append = (target: number, at: number, limit: number) => {
    const previous = steps[steps.length - 1];
    const to = Math.max(0, Math.min(overflow, target));
    const from = previous?.to ?? 0;
    if (Math.abs(to - from) <= 0.5) return;
    // 同时跨越多个阈值时合并动画，避免从尚未到达的中间位置起跳。
    if (previous && at - previous.start < 100 && (at === previous.start || at !== harmony?.end)) {
      previous.to = to;
      return;
    }
    if (previous) previous.duration = Math.min(previous.duration, Math.max(1, at - previous.start));
    steps.push({ from, to, start: at, duration: Math.max(1, Math.min(500, (limit - at) * 0.85)) });
  };
  const limit = harmony?.end ?? end;
  for (let from = 0; from < overflow;) {
    const at = crossingTime(line, geometry, from + viewport * 0.7, harmony?.skip);
    if (!Number.isFinite(at)) break;
    const to = overflow - from <= viewport * 0.6 ? overflow : from + viewport * 0.45;
    append(to, Math.max(line.begin_ms, at), limit);
    from = to;
  }
  if (harmony && harmony.end < end) {
    // 主句结束才跟随仍在演唱的声部。前置和声允许向左回看。
    const pending = [...harmony.skip].filter(i => line.words[i].end_ms > harmony.end)
      .sort((a,b) => line.words[a].begin_ms - line.words[b].begin_ms);
    for (const i of pending) {
      const word = line.words[i];
      const at = Math.max(harmony.end, word.begin_ms);
      const rects = geometry.words[i] ?? [];
      if (!rects.length) continue;
      const progress = (at - word.begin_ms) / Math.max(1, word.end_ms - word.begin_ms);
      const width = rects.reduce((sum, r) => sum + r.width, 0);
      const x = rects[0].x + progress * width;
      let left = steps[steps.length - 1]?.to ?? 0;
      if (x < left || x > left + viewport * 0.7) {
        append(x - viewport * 0.25, at, end);
        left = steps[steps.length - 1]?.to ?? 0;
      }
      while (left < overflow && left + viewport * 0.7 < rects[0].x + width) {
        const fraction = (left + viewport * 0.7 - rects[0].x) / width;
        left = Math.min(overflow, left + viewport * 0.45);
        append(left, Math.max(at, word.begin_ms + fraction * (word.end_ms - word.begin_ms)), end);
      }
    }
  }
  return steps;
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
  if (timed && geometry) return timedScroll(line, geometry, viewport, overflow, line.begin_ms + duration);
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
    step.start = fallback;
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
