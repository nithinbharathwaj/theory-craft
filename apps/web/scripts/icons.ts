import { Resvg } from "@resvg/resvg-js";

export interface Icon {
  readonly name: string;
  readonly size: number;
  readonly source: "icon.svg" | "maskable.svg";
}

export const ICONS: readonly Icon[] = [
  { name: "favicon-32.png", size: 32, source: "icon.svg" },
  { name: "apple-touch-icon.png", size: 180, source: "maskable.svg" },
  { name: "icon-192.png", size: 192, source: "icon.svg" },
  { name: "icon-512.png", size: 512, source: "icon.svg" },
  { name: "maskable-512.png", size: 512, source: "maskable.svg" },
];

export function renderIcon(svg: string, size: number): Buffer {
  const resvg = new Resvg(svg, {
    fitTo: { mode: "width", value: size },
    font: { loadSystemFonts: false },
  });
  return resvg.render().asPng();
}
