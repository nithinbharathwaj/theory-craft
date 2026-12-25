import { groupTitle, shortCommit } from "./format.ts";
import type { Score } from "./history.ts";
import { REPO_URL } from "../../lib/project.ts";
import { ExternalLink } from "../../ui/ExternalLink.tsx";
import styles from "./ScoreboardPage.module.css";

/** Every score, newest first: per mode and level, the items and records that pass. */
export function ScoreTable({ scores }: { readonly scores: readonly Score[] }) {
  return (
    <details className={styles.details}>
      <summary>Every score as a table</summary>
      <table className={styles.table}>
        <thead>
          <tr>
            <th scope="col">Commit</th>
            <th scope="col">Mode · level</th>
            <th scope="col">Items fully matching</th>
            <th scope="col">Records passing</th>
          </tr>
        </thead>
        <tbody>
          {[...scores].reverse().flatMap((score, index) =>
            score.groups.map((group) => (
              <tr key={`${String(index)} ${group.mode} ${group.level}`}>
                <td>
                  <ExternalLink href={`${REPO_URL}/commit/${score.commit}`}>
                    {shortCommit(score.commit)}
                  </ExternalLink>
                </td>
                <td>{groupTitle(group.mode, group.level)}</td>
                <td>
                  {String(group.itemsPassing)} of {String(group.items)}
                </td>
                <td>
                  {String(group.passingRecords)} of {String(group.records)}
                </td>
              </tr>
            )),
          )}
        </tbody>
      </table>
    </details>
  );
}
