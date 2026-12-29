const percent = new Intl.NumberFormat("en", { style: "percent", maximumFractionDigits: 1 });

/** A share from 0 to 1 as a percentage, such as `87.5%`. */
export function formatPercent(value: number): string {
  return percent.format(value);
}

/** The first 8 digits of a commit id. */
export function shortCommit(commit: string): string {
  return commit.slice(0, 8);
}

/** A mode and level as the page names them, such as `Oracle · L4`. */
export function groupTitle(mode: string, level: string): string {
  return `${mode.charAt(0).toUpperCase()}${mode.slice(1)} · ${level}`;
}
