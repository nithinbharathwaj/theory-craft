import { Plus } from "lucide-react";
import { useId, useMemo, useRef, useState } from "react";
import { Navigate, useParams } from "react-router";

import { BuildXmlError, type BuildSkills, readSkills } from "../../lib/build/skills.ts";
import type { BuildCodeProblem } from "../../lib/library/exportCode.ts";
import { type LoadedBuild, useBuildStore } from "../../stores/build.tsx";
import { Banner } from "../../ui/Banner.tsx";
import { Button } from "../../ui/Button.tsx";
import { cx } from "../../ui/cx.ts";
import glass from "../../ui/glass.module.css";
import { PageTitle } from "../../ui/PageTitle.tsx";
import { Skeleton } from "../../ui/Skeleton.tsx";
import { OpeningBuild } from "../build/BuildPage.tsx";
import layout from "../build/BuildPage.module.css";
import { StatsSidebar } from "../stats/StatsSidebar.tsx";
import { mainSkillCost } from "./skillCost.ts";
import { SkillDetail } from "./SkillDetail.tsx";
import { SkillList } from "./SkillList.tsx";
import styles from "./Skills.module.css";
import { useBuildXml } from "./useBuildXml.ts";

const LOADING_ROWS = 6;

function readable(xml: string): BuildSkills | undefined {
  try {
    return readSkills(xml);
  } catch (err: unknown) {
    if (err instanceof BuildXmlError) return undefined;
    throw err;
  }
}

function failedTitle(problem: BuildCodeProblem | undefined): string {
  switch (problem) {
    case "too-large":
      return "This build's code is too large to read its skills.";
    case "base64":
    case "zlib":
      return "This build's code is damaged, so its skills can't be shown.";
    case undefined:
      return "This build's skills couldn't be read.";
  }
}

function Loading() {
  return (
    <div className={styles.columns} role="status">
      <div className={styles.list}>
        {Array.from({ length: LOADING_ROWS }, (_, row) => (
          <Skeleton key={row} shape="block" width="100%" height="48px" />
        ))}
      </div>
      <Skeleton shape="block" width="100%" height="240px" />
      <span className="visually-hidden">Reading the skills…</span>
    </div>
  );
}

interface SkillsBodyProps {
  readonly skills: BuildSkills;
  readonly build: LoadedBuild;
  readonly unavailableId: string;
}

function SkillsBody({ skills, build, unavailableId }: SkillsBodyProps) {
  const [chosen, setChosen] = useState(skills.main ?? 0);
  const heading = useRef<HTMLHeadingElement>(null);
  const { groups, main } = skills;
  const selected = Math.min(chosen, groups.length - 1);
  const group = groups[selected];
  if (group === undefined) {
    return (
      <div className={styles.empty}>
        <strong>No skills yet</strong>
        <p className="caption">This build has no skills.</p>
      </div>
    );
  }
  const mainCost = mainSkillCost(build.result.output);
  return (
    <>
      {main === undefined && (
        <Banner tone="warning" title="Choose a main skill to calculate damage." />
      )}
      <div className={styles.columns}>
        <SkillList
          groups={groups}
          main={main}
          selected={selected}
          mainCost={mainCost}
          onSelect={(index) => {
            setChosen(index);
            requestAnimationFrame(() => {
              heading.current?.focus();
            });
          }}
        />
        <SkillDetail
          key={selected}
          group={group}
          isMain={selected === main}
          mainCost={mainCost}
          unavailableId={unavailableId}
          headingRef={heading}
        />
      </div>
    </>
  );
}

function SkillsScreen({ build }: { readonly build: LoadedBuild }) {
  const titleId = useId();
  const unavailableId = useId();
  const state = useBuildXml(build.input);
  const xml = state.kind === "ready" ? state.xml : "";
  const skills = useMemo(() => (xml === "" ? undefined : readable(xml)), [xml]);

  return (
    <section className={cx(styles.panel, glass.glass)} aria-labelledby={titleId}>
      <header className={styles.header}>
        <PageTitle id={titleId} className="display-small" documentTitle="Skills · theory-craft">
          Skills
        </PageTitle>
        <Button
          variant="ghost"
          disabled
          aria-describedby={unavailableId}
          icon={<Plus size={16} strokeWidth={1.5} aria-hidden="true" />}
        >
          Add skill
        </Button>
      </header>
      <p id={unavailableId} className="caption">
        Adding skills and supports needs the gem list, which isn&apos;t available yet.
      </p>
      {state.kind === "loading" && <Loading />}
      {state.kind === "failed" && <Banner tone="error" title={failedTitle(state.problem)} />}
      {state.kind === "ready" && skills === undefined && (
        <Banner tone="error" title={failedTitle(undefined)} />
      )}
      {skills !== undefined && (
        <SkillsBody
          key={skills.activeSet}
          skills={skills}
          build={build}
          unavailableId={unavailableId}
        />
      )}
    </section>
  );
}

export function SkillsPage() {
  const { buildId } = useParams();
  const build = useBuildStore((s) => s.build);
  const history = useBuildStore((s) =>
    buildId === undefined ? undefined : s.kpiHistory.get(buildId),
  );
  if (buildId === undefined) return <Navigate to="/" replace />;
  if (build?.id !== buildId) return <OpeningBuild buildId={buildId} />;
  return (
    <div className={layout.layout}>
      <StatsSidebar result={build.result} history={history ?? {}} />
      <div className={layout.content}>
        <SkillsScreen key={build.id} build={build} />
      </div>
    </div>
  );
}
