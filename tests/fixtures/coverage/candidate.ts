export function select(enabled: boolean): number {
  if (!enabled) {
    return -1;
  }
  const base = 2;
  const offset = 3;
  return base * 2 + offset - 3;
}
