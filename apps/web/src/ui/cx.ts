/** Join the class names that are non-empty strings, dropping `false` and `undefined`. */
export function cx(...classes: readonly (string | false | undefined)[]): string {
  return classes.filter((c) => typeof c === "string" && c !== "").join(" ");
}
