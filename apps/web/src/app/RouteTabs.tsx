import { NavLink } from "react-router";

import { BUILD_SECTIONS, buildSectionPath } from "./buildSections.ts";
import { cx } from "../ui/cx.ts";
import styles from "./RouteTabs.module.css";

export function RouteTabs({ buildId }: { readonly buildId: string }) {
  return (
    <nav aria-label="Build sections" className={styles.tabs}>
      {BUILD_SECTIONS.map((section) => (
        <NavLink
          key={section.id}
          to={buildSectionPath(buildId, section)}
          className={cx(styles.tab)}
          title={`${section.title} (G then ${section.key.toUpperCase()})`}
        >
          {section.label}
        </NavLink>
      ))}
    </nav>
  );
}
