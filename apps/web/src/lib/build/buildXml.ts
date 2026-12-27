import { type BuildText, MAX_CODE_BYTES, MAX_XML_BYTES } from "../../engine/contract.ts";

export class BuildCodeError extends Error {
  override readonly name = "BuildCodeError";
}

function codeBytes(code: string): Uint8Array<ArrayBuffer> {
  const compact = code.replace(/\s+/g, "");
  if (compact.length > MAX_CODE_BYTES) throw new BuildCodeError("the build code is too large");
  let binary: string;
  try {
    binary = atob(compact.replaceAll("-", "+").replaceAll("_", "/"));
  } catch (err: unknown) {
    throw new BuildCodeError("the build code is not base64", { cause: err });
  }
  return Uint8Array.from(binary, (c) => c.charCodeAt(0));
}

async function inflate(bytes: Uint8Array<ArrayBuffer>): Promise<string> {
  const input = new ReadableStream<BufferSource>({
    start(controller) {
      controller.enqueue(bytes);
      controller.close();
    },
  });
  const reader = input.pipeThrough(new DecompressionStream("deflate")).getReader();
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let size = 0;
  let text = "";
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      size += value.byteLength;
      if (size > MAX_XML_BYTES) {
        await reader.cancel();
        throw new BuildCodeError("the build code inflates past the XML size limit");
      }
      text += decoder.decode(value, { stream: true });
    }
    return text + decoder.decode();
  } catch (err: unknown) {
    if (err instanceof BuildCodeError) throw err;
    throw new BuildCodeError("the build code does not inflate to UTF-8 text", { cause: err });
  }
}

export async function buildXml(input: BuildText): Promise<string> {
  if (input.format === "xml") return input.text;
  return inflate(codeBytes(input.text));
}
