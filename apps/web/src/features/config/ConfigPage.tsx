import { startTransition, useId, useMemo, useOptimistic } from "react";
import { Navigate, useParams } from "react-router";

import type { ConfigSection, ConfigValue } from "../../engine/contract.ts";
import { EngineError } from "../../engine/EngineError.ts";
import { mechanicMessage } from "../../engine/mechanics.ts";
import { BuildCodeError } from "../../lib/library/exportCode.ts";
import { type LoadedBuild, useBuildStore } from "../../stores/build.tsx";
import { Banner } from "../../ui/Banner.tsx";
import { Button } from "../../ui/Button.tsx";
import { cx } from "../../ui/cx.ts";
import glass from "../../ui/glass.module.css";
import { PageTitle } from "../../ui/PageTitle.tsx";
import { Skeleton } from "../../ui/Skeleton.tsx";
import { toast } from "../../ui/toast/toastStore.ts";
import { OpeningBuild } from "../build/BuildPage.tsx";
import layout from "../build/BuildPage.module.css";
import { StatsSidebar } from "../stats/StatsSidebar.tsx";
import {
  type RowView,
  changedInputs,
  configDefaults,
  inputToSave,
  viewSections,
  withInputs,
} from "./configModel.ts";
import { ConfigXmlError, type SavedConfig, writeConfigInputs } from "./configXml.ts";
import styles from "./ConfigPage.module.css";
import { ConfigSectionPanel } from "./ConfigSectionPanel.tsx";
import { useConfigData } from "./useConfigData.ts";

type Changes = ReadonlyMap<string, ConfigValue | undefined>;

const FILTERS = { query: "", changedOnly: false, showAll: false } as const;

function summary(count: number): string {
  if (count === 0) return "All options at their defaults";
  return `${String(count)} ${count === 1 ? "option" : "options"} changed from the defaults`;
}

interface ConfigOptionsProps {
  readonly buildId: string;
  readonly sections: readonly ConfigSection[];
  readonly saved: SavedConfig;
}

function ConfigOptions({ buildId, sections, saved }: ConfigOptionsProps) {
  const editBuild = useBuildStore((s) => s.editBuild);
  const [shown, addOptimistic] = useOptimistic(saved, withInputs);
  const defaults = useMemo(() => configDefaults(sections), [sections]);
  const changed = changedInputs(sections, shown, defaults);
  const views = viewSections(sections, shown, defaults, FILTERS);

  const apply = (changes: Changes) => {
    startTransition(async () => {
      addOptimistic(changes);
      try {
        await editBuild(buildId, (xml) => writeConfigInputs(xml, changes));
      } catch (err: unknown) {
        if (!isExpected(err)) {
          globalThis.reportError(err);
          return;
        }
        toast({
          tone: "error",
          title: "Couldn't apply the change",
          body: "The build was not recalculated. Try again.",
        });
      }
    });
  };
  const change = (view: RowView, value: ConfigValue | undefined) => {
    apply(new Map([[view.option.var, inputToSave(value, view.state)]]));
  };

  return (
    <>
      <p className={styles.summary}>
        <span role="status">{summary(changed.size)}</span>
      </p>
      <div className={styles.columns}>
        {views.map((section) => (
          <ConfigSectionPanel key={section.title} section={section} onChange={change} />
        ))}
      </div>
    </>
  );
}

function Loading() {
  return (
    <div className={styles.columns} aria-busy="true">
      <span className="visually-hidden">Loading the configuration…</span>
      {[0, 1].map((panel) => (
        <div key={panel} className={cx(styles.panel, styles.skeletonPanel, glass.glass)}>
          <Skeleton shape="line" width="40%" />
          <Skeleton shape="block" width="100%" height="160px" />
        </div>
      ))}
    </div>
  );
}

function isExpected(err: unknown): boolean {
  return (
    err instanceof EngineError || err instanceof ConfigXmlError || err instanceof BuildCodeError
  );
}

const UNMODELLED = mechanicMessage("config.options");

function ConfigScreen({ build }: { readonly build: LoadedBuild }) {
  const { data, retry } = useConfigData(build.input);
  const titleId = useId();
  const unmodelled = build.result.diagnostics.some(
    (d) => d.code === "unsupported-mechanic" && d.message === UNMODELLED,
  );
  return (
    <section className={styles.screen} aria-labelledby={titleId}>
      <PageTitle
        id={titleId}
        className="display-small"
        documentTitle="Configuration · theory-craft"
      >
        Configuration
      </PageTitle>
      {unmodelled && (
        <Banner tone="warning" title="Some options don't affect the numbers yet">
          {UNMODELLED}
        </Banner>
      )}
      {data.status === "loading" && <Loading />}
      {data.status === "failed" && (
        <Banner
          tone="error"
          title="Couldn't load the configuration"
          actions={<Button onClick={retry}>Try again</Button>}
        >
          The options or this build's saved settings could not be read.
        </Banner>
      )}
      {data.status === "ready" && (
        <ConfigOptions buildId={build.id} sections={data.sections} saved={data.saved} />
      )}
    </section>
  );
}

export function ConfigPage() {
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
        <ConfigScreen key={build.id} build={build} />
      </div>
    </div>
  );
}
