import { Calculator, Gem, Network, Shield, SlidersHorizontal } from "lucide-react";
import { useId } from "react";
import { Link, Navigate, useParams } from "react-router";

import { type BuildSection, findBuildSection } from "../../app/buildSections.ts";
import { useBuildStore } from "../../stores/build.tsx";
import { cx } from "../../ui/cx.ts";
import glass from "../../ui/glass.module.css";
import { PageTitle } from "../../ui/PageTitle.tsx";
import { StatsSidebar } from "../stats/StatsSidebar.tsx";
import { OpeningBuild } from "./BuildPage.tsx";
import layout from "./BuildPage.module.css";
import styles from "./ComingLaterPage.module.css";

const ICONS = {
  tree: Network,
  skills: Gem,
  items: Shield,
  calcs: Calculator,
  config: SlidersHorizontal,
} as const;

function ComingLater({ section }: { readonly section: BuildSection }) {
  const Icon = ICONS[section.id];
  const titleId = useId();
  return (
    <section className={cx(styles.panel, glass.glass)} aria-labelledby={titleId}>
      <PageTitle
        id={titleId}
        className="display-small"
        documentTitle={`${section.title} · theory-craft`}
      >
        {section.title}
      </PageTitle>
      <div className={styles.empty}>
        <span className={styles.emblem}>
          <Icon size={24} strokeWidth={1.5} aria-hidden="true" />
        </span>
        <div className={styles.text}>
          <p className={styles.heading}>Coming in a later version</p>
          <p className={styles.body}>
            This screen isn&apos;t built yet. The stats on the left and the build overview already
            work.
          </p>
        </div>
      </div>
      <Link to=".." relative="path" className={styles.action}>
        Back to the build overview
      </Link>
    </section>
  );
}

export function ComingLaterPage() {
  const { buildId, section: sectionId } = useParams();
  const build = useBuildStore((s) => s.build);
  const history = useBuildStore((s) =>
    buildId === undefined ? undefined : s.kpiHistory.get(buildId),
  );
  const section = findBuildSection(sectionId);
  if (buildId === undefined) return <Navigate to="/" replace />;
  if (section === undefined) return <Navigate to=".." relative="path" replace />;
  if (build?.id !== buildId) return <OpeningBuild buildId={buildId} />;
  return (
    <div className={layout.layout}>
      <StatsSidebar result={build.result} history={history ?? {}} />
      <div className={layout.content}>
        <ComingLater key={section.id} section={section} />
      </div>
    </div>
  );
}
