const ASSET_PACKAGE = /^assets\/pob-[0-9a-f]{8}-[0-9a-f]{12}\//;

export function isGameArt(path: string): boolean {
  return path.startsWith("art/") || ASSET_PACKAGE.test(path);
}
