import { type ReactNode, createContext, useContext } from "react";

import type { ItemRarity } from "../../engine/contract.ts";
import type { SlotName } from "../../lib/build/items.ts";

export interface SlotInfo {
  readonly name: SlotName;
  readonly label: string;
  readonly icon: string | undefined;
}

export const SLOTS: readonly SlotInfo[] = [
  { name: "Weapon 1", label: "Weapon", icon: "icon_weapon" },
  { name: "Helmet", label: "Helmet", icon: "icon_helmet" },
  { name: "Weapon 2", label: "Off hand", icon: "icon_weapon_2" },
  { name: "Amulet", label: "Amulet", icon: "icon_amulet" },
  { name: "Body Armour", label: "Body armour", icon: "icon_body_armour" },
  { name: "Gloves", label: "Gloves", icon: "icon_gloves" },
  { name: "Boots", label: "Boots", icon: "icon_boots" },
  { name: "Belt", label: "Belt", icon: "icon_belt" },
  { name: "Ring 1", label: "Ring 1", icon: "icon_ring_left" },
  { name: "Ring 2", label: "Ring 2", icon: "icon_ring_right" },
  { name: "Flask 1", label: "Life flask", icon: undefined },
  { name: "Flask 2", label: "Mana flask", icon: undefined },
  { name: "Charm 1", label: "Charm 1", icon: undefined },
  { name: "Charm 2", label: "Charm 2", icon: undefined },
  { name: "Charm 3", label: "Charm 3", icon: undefined },
  { name: "Weapon 1 Swap", label: "Weapon set 2", icon: "icon_weapon_swap" },
  { name: "Weapon 2 Swap", label: "Off hand set 2", icon: "icon_weapon_2_swap" },
];

export function slotLabel(name: string): string {
  return SLOTS.find((slot) => slot.name === name)?.label ?? name;
}

const HEADER_KIND: Readonly<Record<ItemRarity, string>> = {
  NORMAL: "white",
  MAGIC: "magic",
  RARE: "rare",
  UNIQUE: "unique",
  RELIC: "foil",
};

export interface HeaderArt {
  readonly left: string;
  readonly middle: string;
  readonly right: string;
}

export interface ItemArt {
  readonly header: (rarity: ItemRarity) => HeaderArt | undefined;
  readonly separator: (rarity: ItemRarity) => string | undefined;
  readonly slotIcon: (slot: SlotName) => string | undefined;
}

export const FALLBACK_ART: ItemArt = {
  header: () => undefined,
  separator: () => undefined,
  slotIcon: () => undefined,
};

export function itemArt(image: (name: string) => string | undefined): ItemArt {
  return {
    header: (rarity) => {
      const kind = HEADER_KIND[rarity];
      const left = image(`itemsheader${kind}left`);
      const middle = image(`itemsheader${kind}middle`);
      const right = image(`itemsheader${kind}right`);
      return left === undefined || middle === undefined || right === undefined
        ? undefined
        : { left, middle, right };
    },
    separator: (rarity) => image(`itemsseparator${HEADER_KIND[rarity]}`),
    slotIcon: (slot) => {
      const icon = SLOTS.find((info) => info.name === slot)?.icon;
      return icon === undefined ? undefined : image(icon);
    },
  };
}

const ItemArtContext = createContext<ItemArt>(FALLBACK_ART);

export function ItemArtProvider(props: { readonly art: ItemArt; readonly children: ReactNode }) {
  return <ItemArtContext value={props.art}>{props.children}</ItemArtContext>;
}

export function useItemArt(): ItemArt {
  return useContext(ItemArtContext);
}
