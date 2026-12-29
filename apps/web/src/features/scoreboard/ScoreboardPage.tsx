import { ExternalLink } from "../../ui/ExternalLink.tsx";
import { PageTitle } from "../../ui/PageTitle.tsx";
import { Banner } from "../../ui/Banner.tsx";
import { Button } from "../../ui/Button.tsx";
import { Skeleton } from "../../ui/Skeleton.tsx";
import { REPO_URL } from "../../lib/project.ts";
import { formatPercent, groupTitle } from "./format.ts";
import { type History, share, trends } from "./history.ts";
import { HISTORY_URL, loadHistory } from "./loadHistory.ts";
import { ScoreTable } from "./ScoreTable.tsx";
import styles from "./ScoreboardPage.module.css";
import { TrendChart } from "./TrendChart.tsx";
import { useHistory } from "./useHistory.ts";

interface ScoreboardPageProps {
  readonly load?: typeof loadHistory;
}

function Trends({ history }: { readonly history: History }) {
  return (
    <>
      {trends(history.scores).map((trend) => {
        const title = groupTitle(trend.mode, trend.level);
        const latest = trend.points.at(-1);
        return (
          <section key={title} className={styles.trend} aria-label={title}>
            <h2 className="overline">{title}</h2>
            {latest !== undefined && (
              <p className={styles.latest}>
                <span className={styles.hero}>
                  {formatPercent(share(latest.itemsPassing, latest.items))}
                </span>{" "}
                of {String(latest.items)} items fully match in the latest score
              </p>
            )}
            <TrendChart title={title} trend={trend} />
          </section>
        );
      })}
      <ScoreTable scores={history.scores} />
      {history.unreadable > 0 && (
        <p className="caption">
          {String(history.unreadable)} lines of the history are not in a format this page reads.
        </p>
      )}
    </>
  );
}

/** How closely the engine matches Path of Building, score by nightly score. */
export function ScoreboardPage({ load = loadHistory }: ScoreboardPageProps) {
  const { result, retry } = useHistory(load);
  return (
    <article className={styles.page}>
      <PageTitle className="display-title" documentTitle="Parity scoreboard · theory-craft">
        Parity scoreboard
      </PageTitle>
      <p>
        Every night, the crosscheck suite runs theory-craft&apos;s engine over the reference builds
        and compares each result with Path of Building&apos;s. An item fully matches when none of
        its records fails. The scores are loaded from the project&apos;s{" "}
        <ExternalLink href={HISTORY_URL}>GitHub repository</ExternalLink>.
      </p>
      {result === undefined && (
        <div className={styles.loading} aria-busy="true" aria-label="Loading the scores">
          <Skeleton shape="line" width="40%" />
          <Skeleton shape="block" height="160px" />
        </div>
      )}
      {result?.status === "none" && (
        <Banner tone="info" title="No scores yet">
          The first nightly score appears here once the scoreboard job has run on{" "}
          <ExternalLink href={REPO_URL}>main</ExternalLink>.
        </Banner>
      )}
      {result?.status === "failed" && (
        <Banner
          tone="error"
          title="The scores could not be loaded"
          actions={<Button onClick={retry}>Try again</Button>}
        >
          {result.reason}
        </Banner>
      )}
      {result?.status === "ready" && <Trends history={result.history} />}
    </article>
  );
}
