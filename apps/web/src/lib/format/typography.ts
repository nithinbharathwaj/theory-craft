const MINUS = "−";
const THIN_SPACE = " ";

export function typeset(text: string): string {
  return text.replaceAll("-", MINUS).replace(/(\d)([sm])$/, `$1${THIN_SPACE}$2`);
}
