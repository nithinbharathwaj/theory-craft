import type { TreeNode } from "./render/model.ts";

export type SearchIndex = (query: string) => readonly number[];

function words(query: string): string[] {
  return query
    .toLowerCase()
    .split(/\s+/)
    .filter((word) => word !== "");
}

export function createSearchIndex(nodes: readonly TreeNode[]): SearchIndex {
  const entries = nodes
    .filter((node) => node.kind !== "centreArt")
    .map((node) => ({
      id: node.id,
      text: [node.name, ...node.stats, ...node.variants.flatMap((v) => v.stats)]
        .join("\n")
        .toLowerCase(),
    }));
  return (query) => {
    const wanted = words(query);
    if (wanted.length === 0) return [];
    return entries
      .filter((entry) => wanted.every((word) => entry.text.includes(word)))
      .map((entry) => entry.id);
  };
}
