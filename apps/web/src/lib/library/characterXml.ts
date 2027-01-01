export class BuildXmlError extends Error {
  override readonly name = "BuildXmlError";
}

const CHARACTER_ELEMENTS = ["Build", "Tree"] as const;

function parse(xml: string): XMLDocument {
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  if (doc.getElementsByTagName("parsererror").length > 0) {
    throw new BuildXmlError("the build XML does not parse");
  }
  return doc;
}

function child(parent: Element, name: string): Element | undefined {
  return Array.from(parent.children).find((element) => element.tagName === name);
}

export function replaceCharacter(xml: string, fresh: string): string {
  const doc = parse(xml);
  const source = parse(fresh).documentElement;
  const root = doc.documentElement;
  for (const name of CHARACTER_ELEMENTS) {
    const replacement = child(source, name);
    if (replacement === undefined) throw new BuildXmlError(`the new character has no ${name}`);
    const copy = doc.importNode(replacement, true);
    const current = child(root, name);
    if (current === undefined) root.prepend(copy);
    else current.replaceWith(copy);
  }
  return new XMLSerializer().serializeToString(doc);
}
