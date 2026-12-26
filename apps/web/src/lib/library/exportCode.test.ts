import { describe, expect, it } from "vitest";

import { exportCode } from "./exportCode.ts";

async function inflate(code: string): Promise<string> {
  const binary = atob(code.replaceAll("-", "+").replaceAll("_", "/"));
  const bytes = Uint8Array.from(binary, (c) => c.charCodeAt(0));
  const input = new ReadableStream<BufferSource>({
    start(controller) {
      controller.enqueue(bytes);
      controller.close();
    },
  });
  return new Response(input.pipeThrough(new DecompressionStream("deflate"))).text();
}

function noise(length: number): string {
  let seed = 0x9e3779b9;
  let text = "";
  for (let i = 0; i < length; i++) {
    seed ^= seed << 13;
    seed ^= seed >>> 17;
    seed ^= seed << 5;
    text += String.fromCharCode(33 + ((seed >>> 0) % 90));
  }
  return text;
}

describe("exportCode", () => {
  it("encodes XML as zlib in padded URL-safe base64, as Path of Building writes codes", async () => {
    const xml = '<PathOfBuilding2><Build level="1" className="Witch"/></PathOfBuilding2>';

    const code = await exportCode({ format: "xml", text: xml });

    expect(code).toMatch(/^eJ[A-Za-z0-9_-]+=*$/);
    expect(code.length % 4).toBe(0);
    expect(await inflate(code)).toBe(xml);
  });

  it("encodes XML whose compressed form spans several base64 chunks", async () => {
    const xml = `<PathOfBuilding2><Notes>${noise(100_000)}</Notes></PathOfBuilding2>`;

    const code = await exportCode({ format: "xml", text: xml });

    expect(code.length).toBeGreaterThan(2 * 4 * Math.ceil(0x8000 / 3));
    expect(code).not.toMatch(/[+/]/);
    expect(await inflate(code)).toBe(xml);
  });

  it("returns an imported code as it was pasted, without whitespace", async () => {
    expect(await exportCode({ format: "code", text: "  eJw-_\n abc=\r\n" })).toBe("eJw-_abc=");
  });
});
