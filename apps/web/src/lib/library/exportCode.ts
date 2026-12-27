import { type BuildText, MAX_CODE_BYTES, MAX_XML_BYTES } from "../../engine/contract.ts";

const CHUNK = 0x8000;

async function deflate(text: string): Promise<Uint8Array> {
  const bytes = new TextEncoder().encode(text);
  const input = new ReadableStream<BufferSource>({
    start(controller) {
      controller.enqueue(bytes);
      controller.close();
    },
  });
  return new Uint8Array(
    await new Response(input.pipeThrough(new CompressionStream("deflate"))).arrayBuffer(),
  );
}

function base64Url(bytes: Uint8Array): string {
  let binary = "";
  for (let start = 0; start < bytes.length; start += CHUNK) {
    binary += String.fromCharCode(...bytes.subarray(start, start + CHUNK));
  }
  return btoa(binary).replaceAll("+", "-").replaceAll("/", "_");
}

export async function exportCode(build: BuildText): Promise<string> {
  if (build.format === "code") return build.text.replace(/\s+/g, "");
  return base64Url(await deflate(build.text));
}

export type BuildCodeProblem = "base64" | "zlib" | "too-large";

const PROBLEMS: Readonly<Record<BuildCodeProblem, string>> = {
  base64: "the build code is not base64",
  zlib: "the build code is not zlib data",
  "too-large": "the build code is too large",
};

export class BuildCodeError extends Error {
  override readonly name = "BuildCodeError";
  readonly problem: BuildCodeProblem;

  constructor(problem: BuildCodeProblem, options?: ErrorOptions) {
    super(PROBLEMS[problem], options);
    this.problem = problem;
  }
}

function decodeBase64(code: string): Uint8Array<ArrayBuffer> {
  if (!/^[A-Za-z0-9+/_-]*={0,2}$/.test(code)) throw new BuildCodeError("base64");
  try {
    const binary = atob(code.replaceAll("-", "+").replaceAll("_", "/"));
    return Uint8Array.from(binary, (c) => c.charCodeAt(0));
  } catch (err: unknown) {
    throw new BuildCodeError("base64", { cause: err });
  }
}

async function inflate(bytes: Uint8Array<ArrayBuffer>, limit: number): Promise<string> {
  const input = new ReadableStream<BufferSource>({
    start(controller) {
      controller.enqueue(bytes);
      controller.close();
    },
  });
  const reader = input.pipeThrough(new DecompressionStream("deflate")).getReader();
  const decoder = new TextDecoder();
  let text = "";
  let size = 0;
  for (;;) {
    let chunk: ReadableStreamReadResult<Uint8Array>;
    try {
      chunk = await reader.read();
    } catch (err: unknown) {
      throw new BuildCodeError("zlib", { cause: err });
    }
    if (chunk.done) return text + decoder.decode();
    size += chunk.value.byteLength;
    if (size > limit) {
      await reader.cancel().catch(() => undefined);
      throw new BuildCodeError("too-large");
    }
    text += decoder.decode(chunk.value, { stream: true });
  }
}

export async function buildXml(build: BuildText): Promise<string> {
  if (build.format === "xml") return build.text;
  const code = build.text.replace(/\s+/g, "");
  if (code.length > MAX_CODE_BYTES) throw new BuildCodeError("too-large");
  return inflate(decodeBase64(code), MAX_XML_BYTES);
}
