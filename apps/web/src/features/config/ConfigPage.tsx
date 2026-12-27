import { Search } from "lucide-react";
import { startTransition, useId, useMemo, useOptimistic, useState } from "react";
import { Navigate, useParams } from "react-router";

import type { ConfigSection, ConfigValue } from "../../engine/contract.ts";
import { EngineError } from "../../engine/EngineError.ts";
import { mechanicMessage } from "../../engine/mechanics.ts";
import { BuildCodeError } from "../../lib/library/exportCode.ts";
import { type LoadedBuild, useBuildStore } from "../../stores/build.tsx";
import { Banner } from "../../ui/Banner.tsx";
import { Button } from "../../ui/Button.tsx";
import { ConfirmDialog } from "../../ui/ConfirmDialog.tsx";
import { cx } from "../../ui/cx.ts";
import glass from "../../ui/glass.module.css";
import { PageTitle } from "../../ui/PageTitle.tsx";
import { Skeleton } from "../../ui/Skeleton.tsx";
import { toast } from "../../ui/toast/toastStore.ts";
import { OpeningBuild } from "../build/BuildPage.tsx";
import layout from "../build/BuildPage.module.css";
import { StatsSidebar } from "../stats/StatsSidebar.tsx";
import {
  type ConfigFilters,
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

function summary(count: number): string {
  if (count === 0) return "All options at their defaults";
  return `${String(count)} ${count === 1 ? "option" : "options"} changed from the defaults`;
}

function EmptyResult({
  filters,
  onClear,
}: {
  readonly filters: ConfigFilters;
  readonly onClear: () => void;
}) {
  if (filters.changedOnly && filters.query.trim() === "") {
    return <p className={styles.empty}>Everything is at its default.</p>;
  }
  return (
    <div className={styles.empty}>
      <p>No options match “{filters.query.trim()}”.</p>
      <Button onClick={onClear}>Clear search</Button>
    </div>
  );
}

interface ConfigOptionsProps {
  readonly buildId: string;
  readonly sections: readonly ConfigSection[];
  readonly saved: SavedConfig;
}

function ConfigOptions({ buildId, sections, saved }: ConfigOptionsProps) {
  const editBuild = useBuildStore((s) => s.editBuild);
  const [shown, addOptimistic] = useOptimistic(saved, withInputs);
  const [filters, setFilters] = useState<ConfigFilters>({
    query: "",
    changedOnly: false,
    showAll: false,
  });
  const [confirming, setConfirming] = useState(false);
  const defaults = useMemo(() => configDefaults(sections), [sections]);
  const changed = changedInputs(sections, shown, defaults);
  const views = viewSections(sections, shown, defaults, filters);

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
  const resetAll = () => {
    setConfirming(false);
    apply(new Map([...changed].map((name) => [name, undefined])));
  };

  return (
    <>
      <div className={styles.filters}>
        <label className={styles.search}>
          <Search size={16} strokeWidth={1.5} aria-hidden="true" />
          <span className="visually-hidden">Find an option</span>
          <input
            type="search"
            placeholder="Find an option"
            value={filters.query}
            onChange={(event) => {
              setFilters({ ...filters, query: event.target.value });
            }}
          />
        </label>
        <label className={styles.toggle}>
          <input
            type="checkbox"
            checked={filters.changedOnly}
            onChange={(event) => {
              setFilters({ ...filters, changedOnly: event.target.checked });
            }}
          />
          Changed only
        </label>
        <label className={styles.toggle}>
          <input
            type="checkbox"
            checked={filters.showAll}
            onChange={(event) => {
              setFilters({ ...filters, showAll: event.target.checked });
            }}
          />
          Show all options
        </label>
      </div>
      <p className={styles.summary}>
        <span role="status">{summary(changed.size)}</span>
        {changed.size > 0 && (
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              setConfirming(true);
            }}
          >
            Reset all…
          </Button>
        )}
      </p>
      {views.length === 0 ? (
        <EmptyResult
          filters={filters}
          onClear={() => {
            setFilters({ ...filters, query: "" });
          }}
        />
      ) : (
        <div className={styles.columns}>
          {views.map((section) => (
            <ConfigSectionPanel key={section.title} section={section} onChange={change} />
          ))}
        </div>
      )}
      <ConfirmDialog
        open={confirming}
        title={`Reset all ${String(changed.size)} options to their defaults?`}
        body="The stats are recalculated with the default assumptions."
        confirmLabel="Reset all"
        onConfirm={resetAll}
        onClose={() => {
          setConfirming(false);
        }}
      />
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
