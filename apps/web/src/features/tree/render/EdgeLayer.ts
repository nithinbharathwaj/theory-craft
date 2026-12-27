import { Buffer, BufferUsage, Geometry, Mesh, Shader, UniformGroup } from "pixi.js";

import { COLOR, NUMBER } from "../../../styles/tokens.ts";
import {
  mergeRanges,
  writeEdgeStates,
  type EdgeBuffers,
  type EdgeState,
  type VertexRange,
} from "./edgeMesh.ts";

const VERTEX = `
in vec2 aPosition;
in vec2 aNormal;
in float aState;

uniform mat3 uProjectionMatrix;
uniform mat3 uWorldTransformMatrix;
uniform mat3 uTransformMatrix;
uniform float uScale;
uniform vec4 uWidths;
uniform float uDimmedWidth;
uniform vec4 uUnallocated;
uniform vec4 uAllocated;
uniform vec4 uPreview;
uniform vec4 uRemoval;
uniform vec4 uDimmed;

out vec4 vColor;

void main() {
  int state = int(aState + 0.5);
  float width = state == 0 ? uWidths.x : state == 1 ? uWidths.y : state == 2 ? uWidths.z
    : state == 3 ? uWidths.w : uDimmedWidth;
  vec4 colour = state == 0 ? uUnallocated : state == 1 ? uAllocated : state == 2 ? uPreview
    : state == 3 ? uRemoval : uDimmed;
  vec2 position = aPosition + aNormal * (0.5 * width / uScale);
  mat3 mvp = uProjectionMatrix * uWorldTransformMatrix * uTransformMatrix;
  gl_Position = vec4((mvp * vec3(position, 1.0)).xy, 0.0, 1.0);
  vColor = vec4(colour.rgb * colour.a, colour.a);
}
`;

const FRAGMENT = `
in vec4 vColor;
out vec4 finalColor;

void main() {
  finalColor = vColor;
}
`;

function rgba(hex: number, alpha = 1): Float32Array {
  return new Float32Array([
    ((hex >> 16) & 0xff) / 255,
    ((hex >> 8) & 0xff) / 255,
    (hex & 0xff) / 255,
    alpha,
  ]);
}

function px(width: number): number {
  return Math.min(3, Math.max(1, width));
}

function edgeUniforms() {
  const thin = px(NUMBER["effect.tree.edgeWidthPx"]);
  const thick = px(NUMBER["effect.tree.edgeAllocatedWidthPx"]);
  return new UniformGroup({
    uScale: { value: 1, type: "f32" },
    uWidths: { value: new Float32Array([thin, thick, thick, thin]), type: "vec4<f32>" },
    uDimmedWidth: { value: thin, type: "f32" },
    uUnallocated: { value: rgba(COLOR["tree.edge"]), type: "vec4<f32>" },
    uAllocated: { value: rgba(COLOR["tree.edgeAllocated"]), type: "vec4<f32>" },
    uPreview: { value: rgba(COLOR["tree.edgePath"]), type: "vec4<f32>" },
    uRemoval: { value: rgba(COLOR["tree.edgeRemove"]), type: "vec4<f32>" },
    uDimmed: {
      value: rgba(COLOR["tree.edge"], NUMBER["effect.tree.searchDimAlpha"]),
      type: "vec4<f32>",
    },
  });
}

export class EdgeLayer {
  readonly mesh: Mesh<Geometry, Shader>;
  readonly #buffers: EdgeBuffers;
  readonly #states: Buffer;
  readonly #uniforms = edgeUniforms();
  #current: readonly EdgeState[];
  #pending: VertexRange | undefined;

  constructor(buffers: EdgeBuffers) {
    this.#buffers = buffers;
    this.#current = buffers.ranges.map(() => "unallocated");
    this.#states = new Buffer({
      data: buffers.states,
      usage: BufferUsage.VERTEX | BufferUsage.COPY_DST,
    });
    const geometry = new Geometry({
      attributes: {
        aPosition: { buffer: buffers.positions, format: "float32x2" },
        aNormal: { buffer: buffers.normals, format: "float32x2" },
        aState: { buffer: this.#states, format: "float32" },
      },
      indexBuffer: buffers.indices,
    });
    const shader = Shader.from({
      gl: { vertex: VERTEX, fragment: FRAGMENT },
      resources: { edgeUniforms: this.#uniforms },
    });
    this.mesh = new Mesh({ geometry, shader });
    this.mesh.eventMode = "none";
  }

  setStates(next: readonly EdgeState[]): void {
    const span = writeEdgeStates(this.#buffers.states, this.#buffers.ranges, this.#current, next);
    this.#current = next;
    this.#pending = mergeRanges(this.#pending, span);
  }

  flush(): void {
    if (this.#pending === undefined) return;
    const bytes = Float32Array.BYTES_PER_ELEMENT;
    this.#states.update(this.#pending.count * bytes, this.#pending.first * bytes);
    this.#pending = undefined;
  }

  setScale(scale: number): void {
    this.#uniforms.uniforms.uScale = scale;
  }
}
