import { Graphics } from "pixi.js";

import { COLOR, NUMBER } from "../../../styles/tokens.ts";
import { EFFECT_ART_EXTENT, NODE_EXTENT, type NodeKind } from "./model.ts";

const STROKE = 3;

interface Palette {
  readonly fill: number;
  readonly stroke: number;
}

function palette(kind: NodeKind, allocated: boolean): Palette {
  const ascendancy = kind === "ascendancySmall" || kind === "ascendancyNotable";
  if (allocated) {
    return {
      fill: COLOR["tree.nodeFillAllocated"],
      stroke: ascendancy ? COLOR["tree.ascendancyRing"] : COLOR["tree.nodeStrokeAllocated"],
    };
  }
  return {
    fill: COLOR["tree.nodeFill"],
    stroke: ascendancy ? COLOR["tree.ascendancyRing"] : COLOR["tree.nodeStroke"],
  };
}

function ringed(g: Graphics, inner: number, outer: number, colours: Palette): Graphics {
  return g
    .circle(0, 0, inner)
    .fill(colours.fill)
    .stroke({ width: STROKE, color: colours.stroke })
    .circle(0, 0, outer)
    .stroke({ width: STROKE, color: colours.stroke });
}

function wedges(g: Graphics, radius: number, colours: Palette): Graphics {
  g.circle(0, 0, radius).fill(colours.fill).stroke({ width: STROKE, color: colours.stroke });
  for (const angle of [0, (2 * Math.PI) / 3, (4 * Math.PI) / 3]) {
    g.moveTo(0, 0).lineTo(radius * Math.sin(angle), -radius * Math.cos(angle));
  }
  return g.stroke({ width: STROKE / 2, color: colours.stroke });
}

function sunburst(g: Graphics, radius: number, color: number, alpha = 1): Graphics {
  const rays = 12;
  for (let i = 0; i < rays; i += 1) {
    const a = (2 * Math.PI * i) / rays;
    const half = Math.PI / rays / 2;
    g.poly([
      0,
      0,
      radius * Math.sin(a - half),
      -radius * Math.cos(a - half),
      radius * Math.sin(a + half),
      -radius * Math.cos(a + half),
    ]);
  }
  return g.fill({ color, alpha });
}

export function drawNodeGlyph(kind: NodeKind, allocated: boolean): Graphics {
  const g = new Graphics();
  const colours = palette(kind, allocated);
  const r = NODE_EXTENT[kind] / 2;
  switch (kind) {
    case "small":
    case "ascendancySmall":
      return g.circle(0, 0, r).fill(colours.fill).stroke({ width: STROKE, color: colours.stroke });
    case "attribute":
      return wedges(g, r, colours);
    case "notable":
    case "ascendancyNotable":
      return ringed(g, 27, r, colours);
    case "keystone":
      return g
        .circle(0, 0, 41)
        .fill(colours.fill)
        .stroke({ width: STROKE, color: colours.stroke })
        .regularPoly(0, 0, r, 8, Math.PI / 8)
        .stroke({ width: STROKE, color: colours.stroke });
    case "jewelSocket":
      return g
        .regularPoly(0, 0, r, 6)
        .fill(COLOR["tree.nodeFill"])
        .stroke({ width: STROKE, color: colours.stroke })
        .circle(0, 0, 20)
        .fill(allocated ? COLOR["tree.nodeFillAllocated"] : COLOR["tree.nodeFill"])
        .stroke({ width: STROKE, color: colours.stroke });
    case "ascendancyStart":
      return g.regularPoly(0, 0, r, 4).fill(COLOR["tree.ascendancyRing"]);
    case "classStart":
      return g
        .circle(0, 0, r)
        .stroke({ width: STROKE * 2, color: COLOR["tree.classStartRing"], alpha: 0.5 });
    case "centreArt":
      return sunburst(g, r, COLOR["tree.centreArt"]);
    default: {
      const unreachable: never = kind;
      throw new Error(`no glyph for ${String(unreachable)}`);
    }
  }
}

export function drawEffectGlow(): Graphics {
  const r = EFFECT_ART_EXTENT / 2;
  const alpha = NUMBER["effect.tree.glowAlpha"];
  return sunburst(new Graphics(), r, COLOR["tree.glow"], alpha / 2)
    .circle(0, 0, r * 0.45)
    .stroke({ width: r * 0.08, color: COLOR["tree.glow"], alpha });
}

export function drawRing(kind: NodeKind, color: number, scale = 1): Graphics {
  return new Graphics()
    .circle(0, 0, (NODE_EXTENT[kind] / 2) * scale + STROKE * 2)
    .stroke({ width: STROKE * 2, color });
}
