import { Application, Container, Sprite, type Texture } from "pixi.js";

import { COLOR, NUMBER } from "../../../styles/tokens.ts";
import {
  RUBBER_BAND_RESISTANCE,
  SPRING_BACK_MS,
  clampCentre,
  constrainPan,
  fit,
  panBy,
  toScreen,
  toTree,
  visibleBox,
  zoomAbout,
  zoomLimits,
  zoomWithin,
  type Camera,
  type Size,
  type ZoomLimits,
} from "./camera.ts";
import type { TreeFocus, TreePreview, TreeViewState, TreeViewStore } from "../treeViewStore.ts";
import { CULL_CELL_SIZE, buildCullGrid, queryBox, type CullGrid } from "./cullGrid.ts";
import { EdgeLayer } from "./EdgeLayer.ts";
import { buildEdgeBuffers } from "./edgeMesh.ts";
import { drawEffectGlow, drawNodeGlyph, drawRing } from "./glyphs.ts";
import { hitNode } from "./hit.ts";
import { STILL, addSample, glideStep, releaseVelocity, type PointerSample } from "./inertia.ts";
import { nextLod, type Lod } from "./lod.ts";
import {
  CLOSE_ARC_STEP_RADIANS,
  boxAround,
  nodeBox,
  unionBox,
  type NodeKind,
  type Point,
  type TreeModel,
  type TreeNode,
} from "./model.ts";
import {
  edgeStates,
  effectArtAlpha,
  isEffectArtShownAt,
  isNodeShownAt,
  nodeAlpha,
} from "./sceneState.ts";

export interface TreeHover {
  readonly node: number;
  readonly at: Point;
}

export interface TreeControllerDeps {
  readonly host: HTMLElement;
  readonly model: TreeModel;
  readonly store: TreeViewStore;
  readonly reducedMotion: () => boolean;
  readonly onContextLost: () => void;
  readonly onContextRestored: () => void;
  readonly onHover?: (hover: TreeHover | null) => void;
  readonly onActivate?: (node: number) => void;
  readonly onMenu?: (hover: TreeHover) => void;
}

type Motion =
  | { readonly kind: "still" }
  | { readonly kind: "glide"; readonly velocity: Point }
  | {
      readonly kind: "zoom";
      readonly from: Camera;
      readonly anchor: Point;
      readonly factor: number;
      readonly started: number;
    }
  | {
      readonly kind: "spring";
      readonly from: Camera;
      readonly to: Camera;
      readonly started: number;
    };

interface NodeSprites {
  readonly kind: NodeKind;
  readonly node: Sprite;
  readonly effect: Sprite | undefined;
}

const FIT_PADDING = 0.15;
const PINCH_WHEEL_DIVISOR = 100;
const DOUBLE_CLICK_ZOOM = 2;
const CLICK_SLOP_PX = 4;
const SEARCH_RING_SCALE = 1.5;
function easeOut(t: number): number {
  return 1 - (1 - t) ** 3;
}

function progress(started: number, now: number, durationMs: number): number {
  return durationMs <= 0 ? 1 : Math.min(1, (now - started) / durationMs);
}

function isWebGl2Available(): boolean {
  const probe = document.createElement("canvas").getContext("webgl2");
  if (probe === null) return false;
  probe.getExtension("WEBGL_lose_context")?.loseContext();
  return true;
}

export class TreeUnavailableError extends Error {
  override readonly name = "TreeUnavailableError";
}

export class TreeController {
  readonly #app: Application;
  readonly #deps: TreeControllerDeps;
  readonly #world = new Container();
  readonly #rings = new Container();
  readonly #edges: EdgeLayer;
  readonly #textures = new Map<string, Texture>();
  readonly #sprites: readonly NodeSprites[];
  readonly #grid: CullGrid;
  readonly #positions: ReadonlyMap<number, Point>;
  readonly #pointers = new Map<number, Point>();
  #resize: ResizeObserver | undefined;
  #unsubscribe: (() => void) | undefined;
  readonly #listeners = new AbortController();
  #allocated: ReadonlySet<number>;
  #preview: TreePreview;
  #matches: ReadonlySet<number> | null;
  #focus: TreeFocus | null;
  #press: { readonly start: Point; moved: boolean } | undefined;
  #hovered: number | undefined;
  #tapped: number | undefined;
  #viewport: Size;
  #limits: ZoomLimits;
  #camera: Camera;
  #raw: Camera;
  #lod: Lod;
  #samples: readonly PointerSample[] = [];
  #motion: Motion = { kind: "still" };
  #visible: ReadonlySet<number> = new Set();

  static async create(deps: TreeControllerDeps): Promise<TreeController> {
    if (!isWebGl2Available()) throw new TreeUnavailableError("WebGL 2 is unavailable");
    const app = new Application();
    await app.init({
      preference: "webgl",
      width: Math.max(1, deps.host.clientWidth),
      height: Math.max(1, deps.host.clientHeight),
      background: COLOR["tree.background"],
      antialias: true,
      autoDensity: true,
      resolution: Math.min(globalThis.devicePixelRatio, 2),
      autoStart: false,
      sharedTicker: false,
    });
    try {
      return new TreeController(app, deps);
    } catch (error) {
      app.destroy({ removeView: true }, { children: true, texture: true, textureSource: true });
      throw error;
    }
  }

  private constructor(app: Application, deps: TreeControllerDeps) {
    this.#app = app;
    this.#deps = deps;
    this.#allocated = deps.store.getState().allocated;
    this.#preview = deps.store.getState().preview;
    this.#matches = deps.store.getState().matches;
    this.#focus = deps.store.getState().focus;
    this.#positions = new Map(deps.model.nodes.map((n) => [n.id, n.position]));
    this.#grid = buildCullGrid(deps.model.nodes.map(nodeBox), CULL_CELL_SIZE);
    this.#viewport = { width: app.screen.width, height: app.screen.height };
    this.#limits = this.#zoomLimits();
    this.#camera = this.#initialCamera();
    this.#raw = this.#camera;
    this.#lod = nextLod(0, this.#camera.scale);

    const effects = new Container();
    const nodes = new Container();
    for (const layer of [this.#world, effects, nodes, this.#rings]) layer.eventMode = "none";
    this.#edges = new EdgeLayer(
      buildEdgeBuffers(deps.model.edges, this.#positions, CLOSE_ARC_STEP_RADIANS),
    );
    this.#world.addChild(effects, this.#edges.mesh, nodes, this.#rings);
    app.stage.eventMode = "none";
    app.stage.addChild(this.#world);

    const glow = app.renderer.generateTexture({ target: drawEffectGlow(), resolution: 1 });
    this.#textures.set("glow", glow);
    this.#sprites = deps.model.nodes.map((n) => {
      const node = this.#placed(this.#texture(n.kind, false), n.position);
      (n.kind === "centreArt" ? effects : nodes).addChild(node);
      if (n.kind === "centreArt") node.alpha = NUMBER["effect.tree.centreArtAlpha"];
      const effect = n.hasEffectArt ? this.#placed(glow, n.position) : undefined;
      if (effect !== undefined) effects.addChild(effect);
      return { kind: n.kind, node, effect };
    });

    app.canvas.style.touchAction = "none";
    app.canvas.style.display = "block";
    this.#applyAllocation();
    deps.host.appendChild(app.canvas);
    try {
      this.#listen(app.canvas);
      this.#resize = new ResizeObserver(() => {
        this.#onResize();
      });
      this.#resize.observe(deps.host);
      app.ticker.add(() => {
        this.#tick();
      });
      this.#unsubscribe = deps.store.subscribe((state) => {
        this.#setState(state);
      });
      this.#frame();
    } catch (error) {
      this.#detach();
      throw error;
    }
  }

  destroy(): void {
    this.#detach();
    this.#app.destroy({ removeView: true }, { children: true, texture: true, textureSource: true });
    this.#textures.clear();
  }

  #detach(): void {
    this.#listeners.abort();
    this.#unsubscribe?.();
    this.#resize?.disconnect();
    this.#app.ticker.stop();
  }

  screenPoint(id: number): Point | undefined {
    const position = this.#positions.get(id);
    return position === undefined ? undefined : toScreen(this.#camera, this.#viewport, position);
  }

  centreOn(id: number, scale: number = this.#camera.scale): void {
    const position = this.#positions.get(id);
    if (position === undefined) return;
    this.#motion = { kind: "still" };
    const clamped = Math.min(this.#limits.max, Math.max(this.#limits.min, scale));
    this.#setCamera({ centre: position, scale: clamped });
    this.#applyCamera();
  }

  #setState({ allocated, preview, matches, focus }: TreeViewState): void {
    if (focus !== this.#focus) {
      this.#focus = focus;
      if (focus !== null) this.centreOn(focus.node);
    }
    if (allocated === this.#allocated && preview === this.#preview && matches === this.#matches) {
      return;
    }
    this.#allocated = allocated;
    this.#preview = preview;
    this.#matches = matches;
    this.#applyAllocation();
    this.#frame();
  }

  #ringTexture(kind: NodeKind, color: number, scale = 1): Texture {
    const key = `ring:${kind}:${String(color)}:${String(scale)}`;
    const cached = this.#textures.get(key);
    if (cached !== undefined) return cached;
    const ring = drawRing(kind, color, scale);
    const texture = this.#app.renderer.generateTexture({ target: ring, resolution: 2 });
    ring.destroy();
    this.#textures.set(key, texture);
    return texture;
  }

  #texture(kind: NodeKind, allocated: boolean): Texture {
    const key = `${kind}:${String(allocated)}`;
    const cached = this.#textures.get(key);
    if (cached !== undefined) return cached;
    const glyph = drawNodeGlyph(kind, allocated);
    const texture = this.#app.renderer.generateTexture({ target: glyph, resolution: 2 });
    glyph.destroy();
    this.#textures.set(key, texture);
    return texture;
  }

  #placed(texture: Texture, position: Point): Sprite {
    const sprite = new Sprite(texture);
    sprite.anchor.set(0.5);
    sprite.position.set(position.x, position.y);
    sprite.eventMode = "none";
    sprite.visible = false;
    return sprite;
  }

  #zoomLimits(): ZoomLimits {
    return zoomLimits(
      this.#deps.model.bounds,
      this.#viewport,
      NUMBER["motion.tree.zoomMinFitFraction"],
      NUMBER["motion.tree.zoomMaxNodePx"],
    );
  }

  #initialCamera(): Camera {
    const chosen = this.#deps.model.nodes.filter((n) => this.#allocated.has(n.id));
    const box =
      chosen.length === 0
        ? this.#deps.model.bounds
        : unionBox(chosen.map((n) => boxAround(n.position, 0)));
    return fit(box, this.#viewport, FIT_PADDING, this.#limits);
  }

  #applyAllocation(): void {
    this.#deps.model.nodes.forEach((n, i) => {
      const sprites = this.#sprites[i];
      if (sprites === undefined || n.kind === "centreArt") return;
      sprites.node.texture = this.#texture(n.kind, this.#allocated.has(n.id));
      sprites.node.alpha = nodeAlpha(n.id, this.#preview, this.#matches);
      if (sprites.effect !== undefined) {
        sprites.effect.alpha = effectArtAlpha(n, this.#allocated, this.#preview);
      }
    });
    this.#edges.setStates(
      edgeStates(this.#deps.model.edges, this.#allocated, this.#preview, this.#matches),
    );
    this.#drawRings();
  }

  #drawRings(): void {
    for (const ring of this.#rings.removeChildren()) ring.destroy();
    const preview = this.#preview;
    const previewColor =
      preview.kind === "path" ? COLOR["tree.edgePath"] : COLOR["tree.edgeRemove"];
    for (const n of this.#deps.model.nodes) {
      if (this.#matches?.has(n.id) === true) {
        this.#ring(this.#ringTexture(n.kind, COLOR["tree.searchMatch"], SEARCH_RING_SCALE), n);
      }
      if (preview.kind !== "none" && preview.nodes.has(n.id)) {
        this.#ring(this.#ringTexture(n.kind, previewColor), n);
      }
    }
  }

  #ring(texture: Texture, node: TreeNode): void {
    const ring = this.#placed(texture, node.position);
    ring.visible = true;
    this.#rings.addChild(ring);
  }

  #listen(canvas: HTMLCanvasElement): void {
    const options = { signal: this.#listeners.signal };
    canvas.addEventListener(
      "pointerdown",
      (event) => {
        canvas.setPointerCapture(event.pointerId);
        const at = this.#local(event);
        this.#press = this.#pointers.size === 0 ? { start: at, moved: false } : undefined;
        this.#pointers.set(event.pointerId, at);
        this.#motion = { kind: "still" };
        this.#raw = this.#camera;
        this.#samples = [{ time: event.timeStamp, x: event.clientX, y: event.clientY }];
      },
      options,
    );
    canvas.addEventListener(
      "pointermove",
      (event) => {
        this.#onPointerMove(event);
      },
      options,
    );
    const release = (event: PointerEvent) => {
      this.#onPointerUp(event);
    };
    canvas.addEventListener("pointerup", release, options);
    canvas.addEventListener(
      "pointercancel",
      (event) => {
        this.#press = undefined;
        release(event);
      },
      options,
    );
    canvas.addEventListener(
      "pointerleave",
      () => {
        this.#hover(undefined, { x: 0, y: 0 });
      },
      options,
    );
    canvas.addEventListener(
      "wheel",
      (event) => {
        event.preventDefault();
        this.#onWheel(event);
      },
      { passive: false, signal: this.#listeners.signal },
    );
    canvas.addEventListener(
      "click",
      (event) => {
        const node = this.#tapped;
        this.#tapped = undefined;
        if (node !== undefined && event.detail <= 1) this.#deps.onActivate?.(node);
      },
      options,
    );
    canvas.addEventListener(
      "contextmenu",
      (event) => {
        const at = this.#local(event);
        const node = this.#pick(at);
        if (node === undefined || this.#deps.onMenu === undefined) return;
        event.preventDefault();
        this.#deps.onMenu({ node, at });
      },
      options,
    );
    canvas.addEventListener(
      "dblclick",
      (event) => {
        this.#startZoom(this.#local(event), DOUBLE_CLICK_ZOOM);
      },
      options,
    );
    canvas.addEventListener(
      "webglcontextlost",
      (event) => {
        event.preventDefault();
        this.#motion = { kind: "still" };
        this.#app.ticker.stop();
        this.#deps.onContextLost();
      },
      options,
    );
    canvas.addEventListener(
      "webglcontextrestored",
      () => {
        this.#deps.onContextRestored();
      },
      options,
    );
  }

  #local(event: MouseEvent): Point {
    const rect = this.#app.canvas.getBoundingClientRect();
    return { x: event.clientX - rect.left, y: event.clientY - rect.top };
  }

  #pick(at: Point): number | undefined {
    const point = toTree(this.#camera, this.#viewport, at);
    return hitNode(this.#deps.model.nodes, this.#grid, point, this.#camera.scale, this.#lod)?.id;
  }

  #hover(node: number | undefined, at: Point): void {
    if (node === this.#hovered) return;
    this.#hovered = node;
    this.#deps.onHover?.(node === undefined ? null : { node, at });
  }

  #onPointerMove(event: PointerEvent): void {
    const previous = this.#pointers.get(event.pointerId);
    const current = this.#local(event);
    if (previous === undefined) {
      if (this.#pointers.size === 0) this.#hover(this.#pick(current), current);
      return;
    }
    if (
      this.#press !== undefined &&
      Math.hypot(current.x - this.#press.start.x, current.y - this.#press.start.y) > CLICK_SLOP_PX
    ) {
      this.#press.moved = true;
    }
    const other = [...this.#pointers].find(([id]) => id !== event.pointerId)?.[1];
    this.#pointers.set(event.pointerId, current);
    if (other === undefined) {
      this.#samples = addSample(this.#samples, {
        time: event.timeStamp,
        x: event.clientX,
        y: event.clientY,
      });
      this.#raw = panBy(this.#raw, current.x - previous.x, current.y - previous.y);
    } else {
      const before = Math.hypot(previous.x - other.x, previous.y - other.y);
      const after = Math.hypot(current.x - other.x, current.y - other.y);
      const centre = { x: (current.x + other.x) / 2, y: (current.y + other.y) / 2 };
      const factor = before > 0 ? after / before : 1;
      this.#raw = zoomAbout(this.#raw, this.#viewport, centre, factor, this.#limits);
      this.#raw = panBy(this.#raw, (current.x - previous.x) / 2, (current.y - previous.y) / 2);
      this.#samples = [];
    }
    this.#camera = constrainPan(this.#raw, this.#deps.model.bounds, RUBBER_BAND_RESISTANCE);
    this.#frame();
  }

  #onPointerUp(event: PointerEvent): void {
    if (!this.#pointers.delete(event.pointerId)) return;
    const press = this.#press;
    this.#press = undefined;
    this.#tapped =
      press !== undefined && !press.moved && this.#pointers.size === 0
        ? this.#pick(press.start)
        : undefined;
    if (this.#pointers.size > 0) {
      this.#raw = this.#camera;
      return;
    }
    const velocity = this.#deps.reducedMotion() ? STILL : releaseVelocity(this.#samples);
    this.#samples = [];
    const moving =
      Math.hypot(velocity.x, velocity.y) >= NUMBER["motion.tree.inertiaMinVelocityPxPerS"];
    if (moving) this.#motion = { kind: "glide", velocity };
    else this.#springBack(event.timeStamp);
    this.#frame();
  }

  #onWheel(event: WheelEvent): void {
    const anchor = this.#local(event);
    if (event.ctrlKey) {
      this.#motion = { kind: "still" };
      const factor = Math.exp(-event.deltaY / PINCH_WHEEL_DIVISOR);
      this.#setCamera(this.#zoomWithin(this.#camera, anchor, factor));
      return;
    }
    if (event.deltaY === 0) return;
    const step = NUMBER["motion.tree.zoomStep"];
    this.#startZoom(anchor, event.deltaY < 0 ? step : 1 / step);
  }

  #startZoom(anchor: Point, factor: number): void {
    if (this.#deps.reducedMotion()) {
      this.#motion = { kind: "still" };
      this.#setCamera(this.#zoomWithin(this.#camera, anchor, factor));
      return;
    }
    this.#motion = {
      kind: "zoom",
      from: this.#camera,
      anchor,
      factor,
      started: performance.now(),
    };
    this.#frame();
  }

  #zoomWithin(from: Camera, anchor: Point, factor: number): Camera {
    return zoomWithin(from, this.#viewport, anchor, factor, this.#limits, this.#deps.model.bounds);
  }

  #springBack(now: number): void {
    const to = clampCentre(this.#camera, this.#deps.model.bounds);
    const outside = to.centre.x !== this.#camera.centre.x || to.centre.y !== this.#camera.centre.y;
    if (!outside) return;
    if (this.#deps.reducedMotion()) {
      this.#setCamera(to);
      return;
    }
    this.#motion = { kind: "spring", from: this.#camera, to, started: now };
  }

  #setCamera(camera: Camera): void {
    this.#camera = camera;
    this.#raw = camera;
    this.#frame();
  }

  #onResize(): void {
    const width = Math.max(1, this.#deps.host.clientWidth);
    const height = Math.max(1, this.#deps.host.clientHeight);
    this.#app.renderer.resize(width, height);
    this.#viewport = { width, height };
    this.#limits = this.#zoomLimits();
    const scale = Math.min(this.#limits.max, Math.max(this.#limits.min, this.#camera.scale));
    this.#setCamera(clampCentre({ centre: this.#camera.centre, scale }, this.#deps.model.bounds));
  }

  #advance(now: number, dtMs: number): void {
    const motion = this.#motion;
    switch (motion.kind) {
      case "still":
        return;
      case "glide": {
        const step = glideStep(
          motion.velocity,
          dtMs,
          NUMBER["motion.tree.inertiaTimeConstantMs"],
          NUMBER["motion.tree.inertiaMinVelocityPxPerS"],
        );
        const moved = panBy(this.#camera, step.delta.x, step.delta.y);
        this.#camera = clampCentre(moved, this.#deps.model.bounds);
        this.#raw = this.#camera;
        this.#motion = step.done ? { kind: "still" } : { kind: "glide", velocity: step.velocity };
        return;
      }
      case "zoom": {
        const t = progress(motion.started, now, NUMBER["motion.tree.zoomAnimationMs"]);
        const factor = motion.factor ** easeOut(t);
        this.#camera = this.#zoomWithin(motion.from, motion.anchor, factor);
        this.#raw = this.#camera;
        if (t >= 1) this.#motion = { kind: "still" };
        return;
      }
      case "spring": {
        const t = easeOut(progress(motion.started, now, SPRING_BACK_MS));
        this.#camera = {
          centre: {
            x: motion.from.centre.x + (motion.to.centre.x - motion.from.centre.x) * t,
            y: motion.from.centre.y + (motion.to.centre.y - motion.from.centre.y) * t,
          },
          scale: motion.from.scale,
        };
        this.#raw = this.#camera;
        if (t >= 1) this.#motion = { kind: "still" };
        return;
      }
      default: {
        const unreachable: never = motion;
        throw new Error(`unknown camera motion ${JSON.stringify(unreachable)}`);
      }
    }
  }

  #frame(): void {
    if (!this.#app.ticker.started) this.#app.ticker.start();
  }

  #tick(): void {
    this.#advance(performance.now(), this.#app.ticker.deltaMS);
    this.#applyCamera();
    this.#edges.flush();
    if (this.#motion.kind === "still" && this.#pointers.size === 0) {
      this.#app.ticker.stop();
      this.#app.render();
    }
  }

  #applyCamera(): void {
    const { centre, scale } = this.#camera;
    this.#world.scale.set(scale);
    this.#edges.setScale(scale);
    this.#world.position.set(
      this.#viewport.width / 2 - centre.x * scale,
      this.#viewport.height / 2 - centre.y * scale,
    );
    this.#lod = nextLod(this.#lod, scale);
    const view = visibleBox(this.#camera, this.#viewport);
    const margin = CULL_CELL_SIZE;
    const visible = new Set(
      queryBox(this.#grid, {
        minX: view.minX - margin,
        minY: view.minY - margin,
        maxX: view.maxX + margin,
        maxY: view.maxY + margin,
      }),
    );
    for (const id of this.#visible) if (!visible.has(id)) this.#show(id, false);
    for (const id of visible) this.#show(id, true);
    this.#visible = visible;
  }

  #show(index: number, inView: boolean): void {
    const sprites = this.#sprites[index];
    if (sprites === undefined) return;
    sprites.node.visible = inView && isNodeShownAt(sprites.kind, this.#lod);
    if (sprites.effect !== undefined) {
      sprites.effect.visible = inView && isEffectArtShownAt(this.#lod);
    }
  }
}
