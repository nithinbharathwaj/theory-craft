export interface BuildSection {
  readonly id: "tree" | "skills" | "items" | "calcs" | "config";
  readonly label: string;
  readonly title: string;
  readonly key: string;
}

export const BUILD_SECTIONS: readonly BuildSection[] = [
  { id: "tree", label: "Tree", title: "Passive tree", key: "t" },
  { id: "skills", label: "Skills", title: "Skills", key: "s" },
  { id: "items", label: "Items", title: "Items", key: "i" },
  { id: "calcs", label: "Calcs", title: "Calculations", key: "c" },
  { id: "config", label: "Config", title: "Configuration", key: "o" },
];

export function findBuildSection(id: string | undefined): BuildSection | undefined {
  return BUILD_SECTIONS.find((section) => section.id === id);
}

export function buildSectionPath(buildId: string, section: BuildSection): string {
  return `/b/${encodeURIComponent(buildId)}/${section.id}`;
}
