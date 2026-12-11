const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

function count(n: number, unit: string): string {
  return `${String(n)} ${unit}${n === 1 ? "" : "s"} ago`;
}

/**
 * Describe `now - createdAt` in ms as "just now" or the largest whole unit (minutes, hours or days).
 * A `createdAt` in the future counts as "just now".
 */
export function describeAge(createdAt: number, now: number): string {
  const elapsed = Math.max(0, now - createdAt);
  if (elapsed < MINUTE) return "just now";
  if (elapsed < HOUR) return count(Math.floor(elapsed / MINUTE), "minute");
  if (elapsed < DAY) return count(Math.floor(elapsed / HOUR), "hour");
  return count(Math.floor(elapsed / DAY), "day");
}
