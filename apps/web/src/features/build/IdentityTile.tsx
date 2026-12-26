import { Pencil } from "lucide-react";
import { useId, useState } from "react";
import { Link } from "react-router";

import type { ClassInfo } from "../../engine/contract.ts";
import type { BuildCharacter, LoadedBuild, NewBuild } from "../../stores/build.tsx";
import { useArtStore, useClassArt } from "../../ui/art/artStore.tsx";
import { ClassMedallion } from "../../ui/art/ClassMedallion.tsx";
import type { ArtSubject } from "../../ui/art/manifest.ts";
import { BentoTile } from "../../ui/bento/BentoTile.tsx";
import { Button } from "../../ui/Button.tsx";
import buttonStyles from "../../ui/Button.module.css";
import { cx } from "../../ui/cx.ts";
import fx from "../../ui/fx/fx.module.css";
import { PageTitle } from "../../ui/PageTitle.tsx";
import { slug } from "../new-build/flowState.ts";
import { useClasses } from "../new-build/useClasses.ts";
import { describeAge } from "./age.ts";
import styles from "./BuildOverview.module.css";

const IMPORTED_NAME = "Imported build";
const IMPORT_EDIT_NOTE = "Editing imported builds comes with the passive tree.";

function buildName(build: LoadedBuild): string {
  return build.origin === "new" ? build.name : IMPORTED_NAME;
}

function editUrl(build: NewBuild): string {
  const { className, ascendancyName, level } = build.character;
  const query = new URLSearchParams({
    class: slug(className),
    ascendancy: ascendancyName === null ? "later" : slug(ascendancyName),
    level: String(level),
    edit: build.id,
  });
  return `/new/details?${query.toString()}`;
}

export function artSubject(character: BuildCharacter, classes: readonly ClassInfo[]): ArtSubject {
  const ascendancy = classes
    .find((c) => c.name === character.className)
    ?.ascendancies.find((a) => a.name === character.ascendancyName);
  return ascendancy === undefined
    ? { kind: "class", name: character.className }
    : { kind: "ascendancy", internalId: ascendancy.internalId, name: ascendancy.name };
}

function IdentityArt({ subject }: { readonly subject: ArtSubject }) {
  const art = useClassArt();
  const saveData = useArtStore((state) => state.saveData);
  const failed = useArtStore((state) => state.failed);
  const markFailed = useArtStore((state) => state.markFailed);
  const source = saveData ? undefined : art?.artSource("card", subject);
  if (source === undefined || failed.has(source.src)) return null;
  return (
    <span className={styles.artLayer} aria-hidden="true">
      <span className={styles.artFrame}>
        <img
          className={cx(styles.art, fx.parallax)}
          alt=""
          src={source.src}
          srcSet={source.srcSet}
          sizes="(max-width: 767px) 100vw, 480px"
          width={480}
          height={576}
          decoding="async"
          onError={() => {
            markFailed(source.src);
          }}
        />
      </span>
      <span className={styles.scrim} />
      <span className={fx.spotArt} />
    </span>
  );
}

function EditCharacter({ build }: { readonly build: LoadedBuild }) {
  const noteId = useId();
  const icon = <Pencil size={16} strokeWidth={1.5} aria-hidden="true" />;
  if (build.origin === "new") {
    return (
      <Link
        to={editUrl(build)}
        className={cx(
          buttonStyles.button,
          buttonStyles.secondary,
          buttonStyles.md,
          styles.editLink,
        )}
      >
        {icon}
        Edit character
      </Link>
    );
  }
  return (
    <>
      <Button disabled title={IMPORT_EDIT_NOTE} aria-describedby={noteId} icon={icon}>
        Edit character
      </Button>
      <span id={noteId} hidden>
        {IMPORT_EDIT_NOTE}
      </span>
    </>
  );
}

export function IdentityTile({ build }: { readonly build: LoadedBuild }) {
  const { list } = useClasses();
  const [shownAt] = useState(Date.now);
  const headingId = useId();
  const name = buildName(build);
  const character = build.origin === "new" ? build.character : undefined;
  const subject =
    character === undefined || list.status === "loading"
      ? undefined
      : artSubject(character, list.status === "ready" ? list.classes : []);
  return (
    <BentoTile
      span="hero"
      labelledBy={headingId}
      spot
      fxAttributes="spot parallax"
      className={cx(styles.identity)}
    >
      {subject !== undefined && <IdentityArt subject={subject} />}
      <div className={styles.identityBody}>
        {subject !== undefined && <ClassMedallion subject={subject} size="md" />}
        <PageTitle
          id={headingId}
          title={name}
          className={cx(styles.name)}
          documentTitle={`${name} · theory-craft`}
        >
          {name}
        </PageTitle>
        {character !== undefined && (
          <ul className={styles.chips} aria-label="Character">
            <li className={styles.chip}>{character.className}</li>
            <li className={styles.chip}>{character.ascendancyName ?? "No ascendancy"}</li>
            <li className={styles.chip}>Level {character.level}</li>
          </ul>
        )}
        <p className="caption" title={new Date(build.createdAt).toLocaleString()}>
          {build.origin === "new" ? "Created" : "Imported"} {describeAge(build.createdAt, shownAt)}
        </p>
        <div>
          <EditCharacter build={build} />
        </div>
      </div>
    </BentoTile>
  );
}
