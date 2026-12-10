import { Link } from "react-router";

import { DISCLAIMER } from "../../lib/project.ts";
import { cx } from "../cx.ts";
import styles from "./ArtCredit.module.css";
import { useClassArt } from "./artStore.tsx";

const CREDIT = {
  start: "Class art © Grinding Gear Games, from Path of Building's game files.",
  steps: "Art © Grinding Gear Games.",
} as const;

interface ArtCreditProps {
  readonly where: keyof typeof CREDIT;
  readonly className?: string;
}

export function ArtCredit({ where, className }: ArtCreditProps) {
  if (useClassArt() === undefined) return null;
  return (
    <p className={cx("caption", styles.credit, className)}>
      {CREDIT[where]} {DISCLAIMER} <Link to="/about">About</Link>
    </p>
  );
}
