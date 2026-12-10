import type { ArtSubject, ClassArt } from "./manifest.ts";

export function prefetchCards(
  art: ClassArt,
  subjects: readonly ArtSubject[],
  doc: Document = document,
): void {
  const width = (doc.defaultView?.devicePixelRatio ?? 1) > 1 ? 480 : 320;
  const present = new Set(
    Array.from(doc.head.querySelectorAll<HTMLLinkElement>('link[rel="prefetch"]'), (l) => l.href),
  );
  for (const subject of subjects) {
    const href = art.artUrl("card", subject, width);
    if (href === undefined || present.has(href)) continue;
    const link = doc.createElement("link");
    link.rel = "prefetch";
    link.as = "image";
    link.href = href;
    doc.head.append(link);
    present.add(href);
  }
}
