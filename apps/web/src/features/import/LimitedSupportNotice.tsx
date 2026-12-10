import { Banner } from "../../ui/Banner.tsx";

export const LIMITED_SUPPORT_TEXT =
  "theory-craft calculates attributes, life, mana, spirit, energy shield, armour, evasion and resistances so far, and it only understands some modifiers. Anything it can't read is listed under Diagnostics, and it is never silently ignored.";

export function LimitedSupportNotice() {
  return (
    <Banner tone="info" title="Early version">
      {LIMITED_SUPPORT_TEXT}
    </Banner>
  );
}
