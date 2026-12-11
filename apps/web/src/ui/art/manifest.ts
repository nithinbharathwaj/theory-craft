import { z } from "zod";

import { dataUrl } from "../../engine/dataUrl.ts";

const FILE = z.string().regex(/^[a-z0-9-]+\.[0-9a-f]{16}\.webp$/);

const ItemSchema = z.object({
  card: z.object({ "320": FILE, "480": FILE }),
  medallion: z.object({ "96": FILE, "192": FILE }),
});

export const ArtManifestSchema = z.object({
  pob: z.string().regex(/^[0-9a-f]{8}$/),
  credit: z.string(),
  items: z.record(z.string(), ItemSchema),
});

export type ArtManifest = z.infer<typeof ArtManifestSchema>;

export type ArtSubject =
  | { readonly kind: "class"; readonly name: string }
  | { readonly kind: "ascendancy"; readonly internalId: string; readonly name: string };

export interface ArtWidths {
  readonly card: 320 | 480;
  readonly medallion: 96 | 192;
}

export type ArtKind = keyof ArtWidths;

export interface ArtSource {
  readonly src: string;
  readonly srcSet: string;
}

export interface ClassArt {
  readonly pob: string;
  readonly artUrl: <K extends ArtKind>(
    kind: K,
    subject: ArtSubject,
    width: ArtWidths[K],
  ) => string | undefined;
  readonly artSource: (kind: ArtKind, subject: ArtSubject) => ArtSource | undefined;
}

/** Name the art folder for a PoB commit: `pob-` plus its first 8 characters. */
export function artDirectory(pobCommit: string): string {
  return `pob-${pobCommit.slice(0, 8)}`;
}

/** Return the manifest path, relative to the data base, for a PoB commit. */
export function manifestPath(pobCommit: string): string {
  return `art/${artDirectory(pobCommit)}/manifest.json`;
}

function artKey(subject: ArtSubject): string {
  return subject.kind === "class" ? `class:${subject.name}` : `ascendancy:${subject.internalId}`;
}

export function createClassArt(manifest: ArtManifest, base?: string): ClassArt {
  const url = (file: string) => dataUrl(`art/pob-${manifest.pob}/${file}`, base).href;
  const files = (
    kind: ArtKind,
    subject: ArtSubject,
  ): Readonly<Record<string, string>> | undefined => manifest.items[artKey(subject)]?.[kind];
  return {
    pob: manifest.pob,
    artUrl: (kind, subject, width) => {
      const file = files(kind, subject)?.[String(width)];
      return file === undefined ? undefined : url(file);
    },
    artSource: (kind, subject) => {
      const sizes = files(kind, subject);
      if (sizes === undefined) return undefined;
      const entries = Object.entries(sizes).sort(([a], [b]) => Number(a) - Number(b));
      const largest = entries.at(-1);
      if (largest === undefined) return undefined;
      return {
        src: url(largest[1]),
        srcSet: entries.map(([width, file]) => `${url(file)} ${width}w`).join(", "),
      };
    },
  };
}
