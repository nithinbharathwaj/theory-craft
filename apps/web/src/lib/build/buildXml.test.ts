import { describe, expect, it } from "vitest";

import { MAX_XML_BYTES } from "../../engine/contract.ts";
import { exportCode } from "../library/exportCode.ts";
import { BuildCodeError, buildXml } from "./buildXml.ts";

const XML = '<PathOfBuilding2><Build level="1" className="Witch"/></PathOfBuilding2>';

describe("buildXml", () => {
  it("returns XML input as it is", async () => {
    expect(await buildXml({ format: "xml", text: XML })).toBe(XML);
  });

  it("inflates a Path of Building code, ignoring whitespace", async () => {
    const code = await exportCode({ format: "xml", text: XML });
    const wrapped = `${code.slice(0, 10)}\n  ${code.slice(10)}`;

    expect(await buildXml({ format: "code", text: wrapped })).toBe(XML);
  });

  it.each([
    ["text that is not base64", "not a code!"],
    ["base64 that is not deflate", btoa("plain text")],
  ])("rejects %s with BuildCodeError", async (_, text) => {
    await expect(buildXml({ format: "code", text })).rejects.toThrow(BuildCodeError);
  });

  it("rejects a code that inflates past the XML size limit", async () => {
    const code = await exportCode({ format: "xml", text: " ".repeat(MAX_XML_BYTES + 1) });

    await expect(buildXml({ format: "code", text: code })).rejects.toThrow(
      "the build code inflates past the XML size limit",
    );
  });
});
