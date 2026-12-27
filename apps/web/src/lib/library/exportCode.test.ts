import { describe, expect, it } from "vitest";

import { MAX_CODE_BYTES, MAX_XML_BYTES } from "../../engine/contract.ts";
import { BuildCodeError, buildXml, exportCode } from "./exportCode.ts";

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

describe("buildXml", () => {
  it("inflates a pasted code, whitespace and all, back to its XML", async () => {
    const xml = `<PathOfBuilding2><Notes>${noise(5_000)}</Notes></PathOfBuilding2>`;
    const code = await exportCode({ format: "xml", text: xml });

    expect(
      await buildXml({ format: "code", text: ` ${code.slice(0, 40)}\n${code.slice(40)} ` }),
    ).toBe(xml);
  });

  it("returns XML as it is", async () => {
    expect(await buildXml({ format: "xml", text: "<a/>" })).toBe("<a/>");
  });

  it.each([
    ["not base64", "eJ*w", "base64"],
    ["badly padded base64", "eJw=x", "base64"],
    ["not zlib", "bm90IHpsaWI=", "zlib"],
    ["longer than a build code may be", "A".repeat(MAX_CODE_BYTES + 4), "too-large"],
  ])("rejects a code that is %s with BuildCodeError", async (_, text, problem) => {
    const decoding = buildXml({ format: "code", text });

    await expect(decoding).rejects.toBeInstanceOf(BuildCodeError);
    await expect(decoding).rejects.toMatchObject({ problem });
  });

  it("stops inflating a small code whose XML outgrows the XML limit", async () => {
    const code = await exportCode({ format: "xml", text: "a".repeat(MAX_XML_BYTES + 1) });
    expect(code.length).toBeLessThan(MAX_CODE_BYTES);

    await expect(buildXml({ format: "code", text: code })).rejects.toMatchObject({
      name: "BuildCodeError",
      problem: "too-large",
    });
  });

  it("inflates XML of exactly the XML limit", async () => {
    const xml = "a".repeat(MAX_XML_BYTES);
    const code = await exportCode({ format: "xml", text: xml });

    expect((await buildXml({ format: "code", text: code })).length).toBe(MAX_XML_BYTES);
  });
});
