export type Align = 'left' | 'center' | 'right';
export interface TaskbarConfig {
  enabled: boolean;
  monitor: number;
  side: 'left' | 'right';
  width: number;
  style: 'system' | 'dark' | 'light';
  panel: Align;
  block: Align;
  lines: Align;
  doubleLine: boolean;
}

export function defaultTaskbar(): TaskbarConfig {
  return { enabled: false, monitor: 0, side: 'left', width: 0, style: 'system', panel: 'center', block: 'center', lines: 'center', doubleLine: true };
}
