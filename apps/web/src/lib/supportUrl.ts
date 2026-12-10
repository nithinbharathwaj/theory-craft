export function parseSupportUrl(raw: string | undefined): string | undefined {
  if (raw === undefined || raw.trim() === "") return undefined;
  try {
    const url = new URL(raw);
    return url.protocol === "https:" ? url.href : undefined;
  } catch {
    return undefined;
  }
}

export const SUPPORT_URL = parseSupportUrl(import.meta.env.VITE_SUPPORT_URL);
