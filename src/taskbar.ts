export type Align = 'left' | 'center' | 'right';
export interface TaskbarConfig {
  enabled: boolean;
  side: 'left' | 'right';
  width: number;
  style: 'system' | 'dark' | 'light';
  panel: Align;
  block: Align;
  lines: Align;
  doubleLine: boolean;
}

export function defaultTaskbar(): TaskbarConfig {
  return { enabled: false, side: 'left', width: 0, style: 'system', panel: 'center', block: 'center', lines: 'center', doubleLine: true };
}
