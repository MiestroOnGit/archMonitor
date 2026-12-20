export function clamp(value: number, max: number): number {
  return value > max ? max : value;
}
