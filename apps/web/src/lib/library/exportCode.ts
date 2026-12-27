import type { BuildText } from "../../engine/contract.ts";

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

async function inflate(bytes: Uint8Array<ArrayBuffer>): Promise<string> {
  const input = new ReadableStream<BufferSource>({
    start(controller) {
      controller.enqueue(bytes);
      controller.close();
    },
  });
  return new Response(input.pipeThrough(new DecompressionStream("deflate"))).text();
}

export async function buildXml(build: BuildText): Promise<string> {
  if (build.format === "xml") return build.text;
  const binary = atob(build.text.replace(/\s+/g, "").replaceAll("-", "+").replaceAll("_", "/"));
  return inflate(Uint8Array.from(binary, (c) => c.charCodeAt(0)));
}
