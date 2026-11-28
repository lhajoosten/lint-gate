export function select(enabled: boolean): number {
  if (!enabled) {
    return 0;
  }
  const base = 1;
  const offset = 2;
  return base + offset;
}
