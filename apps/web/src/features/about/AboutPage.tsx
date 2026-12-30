import { Copy } from "lucide-react";
import { Link } from "react-router";

import { dataUrl } from "../../engine/dataUrl.ts";
import {
  DISCLAIMER,
  ISSUES_URL,
  LUCIDE_LICENSE_URL,
  POB_URL,
  REPO_URL,
} from "../../lib/project.ts";
import { SUPPORT_URL } from "../../lib/supportUrl.ts";
import { type BuildState, useBuildStore } from "../../stores/build.tsx";
import { usePreferencesStore } from "../../stores/preferencesContext.tsx";
import { useClassArt } from "../../ui/art/artStore.tsx";
import { Button } from "../../ui/Button.tsx";
import { ExternalLink } from "../../ui/ExternalLink.tsx";
import { PageTitle } from "../../ui/PageTitle.tsx";
import styles from "./AboutPage.module.css";

const FONTS = [
  ["Cinzel", "cinzel"],
  ["Source Sans 3", "source-sans-3"],
  ["Cormorant Garamond", "cormorant-garamond"],
  ["Source Code Pro", "source-code-pro"],
] as const;

function engineText({ engineStatus, engineInfo, restarts }: BuildState): string {
  if (engineStatus === "unavailable") return "Unavailable";
  if (engineInfo === undefined) return "Checking…";
  return restarts > 0 ? `WASM · restarted ${String(restarts)} times this session` : "WASM · ready";
}

function dataText({ engineInfo }: BuildState): string {
  if (engineInfo === undefined) return "Checking…";
  return `Path of Building PoE2 ${engineInfo.pobCommit.slice(0, 8)} · tree ${engineInfo.treeVersion}`;
}

export function AboutPage() {
  const data = useBuildStore(dataText);
  const engine = useBuildStore(engineText);
  const art = useClassArt();
  const gameArt = usePreferencesStore((s) => s.gameArt !== false);
  const setPreference = usePreferencesStore((s) => s.setPreference);
  const versions = [
    ["App", `${__APP_VERSION__} (${__APP_COMMIT__})`],
    ["Data", data],
    [
      "Game art",
      art === undefined ? "Not loaded (simplified graphics)" : `Class art pob-${art.pob} · loaded`,
    ],
    ["Engine", engine],
  ] as const;

  return (
    <article className={styles.page}>
      <PageTitle className="display-title" documentTitle="About · theory-craft">
        About theory-craft
      </PageTitle>
      <p>theory-craft is a free, source-available build planner for Path of Exile 2.</p>
      <p>{DISCLAIMER}</p>
      <p>
        Everything runs in your browser. There are no accounts, no ads and no tracking, and your
        builds never leave this device unless you export them.
      </p>

      <h2 className="overline">Version</h2>
      <dl className={styles.versions}>
        {versions.map(([term, value]) => (
          <div key={term} className={styles.version}>
            <dt>{term}</dt>
            <dd>{value}</dd>
          </div>
        ))}
      </dl>
      <label className={styles.toggle}>
        <input
          type="checkbox"
          role="switch"
          checked={gameArt}
          onChange={(event) => {
            setPreference("gameArt", event.target.checked);
          }}
        />
        Use game art
      </label>
      <div>
        <Button
          variant="ghost"
          icon={<Copy size={16} strokeWidth={1.5} aria-hidden="true" />}
          onClick={() => {
            const text = versions.map(([term, value]) => `${term}: ${value}`).join("\n");
            navigator.clipboard.writeText(text).catch(() => undefined);
          }}
        >
          Copy version info
        </Button>
      </div>

      <h2 className="overline">Credits</h2>
      <h3 className={styles.credit}>Grinding Gear Games</h3>
      <p>
        Path of Exile 2 and its game art are the property of Grinding Gear Games. Game art shown in
        theory-craft (class and ascendancy art, passive tree, gem and slot images) comes from the
        files published by Path of Building and is used in a free fan tool. theory-craft is not
        affiliated with or endorsed by Grinding Gear Games.
      </p>
      <h3 className={styles.credit}>Path of Building Community</h3>
      <p>
        Calculations follow{" "}
        <ExternalLink href={POB_URL}>Path of Building Community (PoE2)</ExternalLink>, MIT licence,
        and are checked against it continuously; the <Link to="/scoreboard">parity scoreboard</Link>{" "}
        shows how closely they match.
      </p>
      <h3 className={styles.credit}>Fonts</h3>
      <p>
        {FONTS.map(([name, dir], i) => (
          <span key={dir}>
            {i > 0 && (i === FONTS.length - 1 ? " and " : ", ")}
            <a href={dataUrl(`fonts/${dir}/OFL.txt`).href}>{name}</a>
          </span>
        ))}
        , under the SIL Open Font Licence 1.1.
      </p>
      <h3 className={styles.credit}>Icons</h3>
      <p>
        <ExternalLink href={LUCIDE_LICENSE_URL}>Lucide</ExternalLink>, ISC licence.
      </p>
      <h3 className={styles.credit}>Licence</h3>
      <p>
        theory-craft&apos;s code is licensed under the Elastic License 2.0. Game art is not covered
        by that licence.
      </p>

      <div className={styles.links}>
        <ExternalLink href={ISSUES_URL} className={styles.buttonLink}>
          Report a problem
        </ExternalLink>
        <ExternalLink href={REPO_URL} className={styles.buttonLink}>
          Source code
        </ExternalLink>
      </div>
      {SUPPORT_URL !== undefined && (
        <p className="caption">
          <ExternalLink href={SUPPORT_URL} className={styles.support}>
            Support the project
          </ExternalLink>
        </p>
      )}
    </article>
  );
}
