import { CircleAlert, Info, Minus, Plus } from "lucide-react";
import { type SubmitEvent, type KeyboardEvent, type ReactNode, type RefObject, useId } from "react";

import type { AscendancyInfo, ClassInfo } from "../../engine/contract.ts";
import { useClassArt } from "../../ui/art/artStore.tsx";
import { ClassMedallion } from "../../ui/art/ClassMedallion.tsx";
import type { ArtSubject } from "../../ui/art/manifest.ts";
import { Chip } from "../../ui/Chip.tsx";
import { cx } from "../../ui/cx.ts";
import glass from "../../ui/glass.module.css";
import { parseLevel } from "./flowState.ts";
import styles from "./NewBuildFlow.module.css";

const PICKS = [1, 50, 90, 100] as const;

export interface DetailsErrors {
  readonly name?: string | undefined;
  readonly level?: string | undefined;
}

interface DetailsStepProps {
  readonly formId: string;
  readonly cls: ClassInfo;
  readonly ascendancy: AscendancyInfo | null;
  readonly name: string;
  readonly levelText: string;
  readonly errors: DetailsErrors;
  readonly busy: boolean;
  readonly mock: boolean;
  readonly banner: ReactNode;
  readonly nameRef: RefObject<HTMLInputElement | null>;
  readonly levelRef: RefObject<HTMLInputElement | null>;
  readonly onName: (name: string) => void;
  readonly onLevel: (text: string) => void;
  readonly onSubmit: () => void;
}

const KEY_STEPS: Readonly<Record<string, (level: number, shift: boolean) => number>> = {
  ArrowUp: (level, shift) => level + (shift ? 10 : 1),
  ArrowDown: (level, shift) => level - (shift ? 10 : 1),
  PageUp: (level) => level + 10,
  PageDown: (level) => level - 10,
  Home: () => 1,
  End: () => 100,
};

function clamp(level: number): number {
  return Math.min(100, Math.max(1, level));
}

function Field(props: {
  readonly id: string;
  readonly label: string;
  readonly hint?: ReactNode;
  readonly error: string | undefined;
  readonly children: ReactNode;
}) {
  return (
    <div className={styles.field}>
      <label htmlFor={props.id} className={styles.label}>
        {props.label}
      </label>
      {props.children}
      {props.hint}
      {props.error !== undefined && (
        <p id={`${props.id}-error`} className={styles.error}>
          <CircleAlert size={16} strokeWidth={1.5} aria-hidden="true" />
          {props.error}
        </p>
      )}
    </div>
  );
}

function Summary({
  cls,
  ascendancy,
  name,
  level,
}: {
  readonly cls: ClassInfo;
  readonly ascendancy: AscendancyInfo | null;
  readonly name: string;
  readonly level: string;
}) {
  const art = useClassArt();
  const subject: ArtSubject =
    ascendancy === null
      ? { kind: "class", name: cls.name }
      : { kind: "ascendancy", internalId: ascendancy.internalId, name: ascendancy.name };
  const backdrop = art?.artUrl("card", subject, 480);
  return (
    <aside className={cx(styles.summary, glass.glass, glass.ring)} aria-label="Summary">
      {backdrop !== undefined && <img className={styles.summaryArt} src={backdrop} alt="" />}
      <ClassMedallion subject={subject} size="lg" />
      <p className={styles.summaryName}>
        {ascendancy === null ? cls.name : `${cls.name} · ${ascendancy.name}`}
      </p>
      <p className={styles.summaryBuild}>{name}</p>
      <dl className={styles.summaryList}>
        <dt>Class</dt>
        <dd>{cls.name}</dd>
        <dt>Ascendancy</dt>
        <dd>{ascendancy?.name ?? "Decide later"}</dd>
        <dt>Level</dt>
        <dd>{level}</dd>
      </dl>
    </aside>
  );
}

export function DetailsStep({ nameRef, levelRef, ...props }: DetailsStepProps) {
  const nameId = useId();
  const levelId = useId();
  const level = parseLevel(props.levelText);
  const describe = (id: string, error: string | undefined, hint?: string) =>
    [error === undefined ? undefined : `${id}-error`, hint]
      .filter((x) => x !== undefined)
      .join(" ") || undefined;
  const onLevelKey = (event: KeyboardEvent<HTMLInputElement>) => {
    const step = KEY_STEPS[event.key];
    if (step === undefined) return;
    event.preventDefault();
    props.onLevel(String(clamp(step(level ?? 1, event.shiftKey))));
  };
  const submit = (event: SubmitEvent) => {
    event.preventDefault();
    props.onSubmit();
  };
  return (
    <div className={styles.details}>
      <div className={styles.detailsMain}>
        {props.banner}
        <form
          id={props.formId}
          className={cx(styles.form, glass.glass, glass.ring)}
          onSubmit={submit}
          noValidate
        >
          <Field
            id={nameId}
            label="Build name"
            error={props.errors.name}
            hint={
              <p id={`${nameId}-hint`} className={styles.hint}>
                Leave it as is, or call it something you&apos;ll recognise.
              </p>
            }
          >
            <input
              ref={nameRef}
              id={nameId}
              className={styles.input}
              value={props.name}
              readOnly={props.busy}
              aria-invalid={props.errors.name !== undefined || undefined}
              aria-describedby={describe(nameId, props.errors.name, `${nameId}-hint`)}
              onFocus={(event) => {
                event.currentTarget.select();
              }}
              onChange={(event) => {
                props.onName(event.target.value);
              }}
            />
          </Field>
          <Field
            id={levelId}
            label="Character level"
            error={props.errors.level}
            hint={
              props.mock && (
                <p className={styles.hint}>
                  <Info size={16} strokeWidth={1.5} aria-hidden="true" />
                  The mock engine only has results for level 1, 50 or 90 without an ascendancy, and
                  level 1 with one.
                </p>
              )
            }
          >
            <div className={styles.levelRow}>
              <span className={styles.number}>
                <button
                  type="button"
                  aria-label="Lower level"
                  disabled={props.busy}
                  onClick={() => {
                    props.onLevel(String(clamp((level ?? 1) - 1)));
                  }}
                >
                  <Minus size={16} strokeWidth={1.5} aria-hidden="true" />
                </button>
                <input
                  ref={levelRef}
                  id={levelId}
                  inputMode="numeric"
                  value={props.levelText}
                  readOnly={props.busy}
                  aria-invalid={props.errors.level !== undefined || undefined}
                  aria-describedby={describe(levelId, props.errors.level)}
                  onKeyDown={onLevelKey}
                  onChange={(event) => {
                    props.onLevel(event.target.value);
                  }}
                />
                <button
                  type="button"
                  aria-label="Raise level"
                  disabled={props.busy}
                  onClick={() => {
                    props.onLevel(String(clamp((level ?? 0) + 1)));
                  }}
                >
                  <Plus size={16} strokeWidth={1.5} aria-hidden="true" />
                </button>
              </span>
              {PICKS.map((pick) => (
                <Chip
                  key={pick}
                  kind="pick"
                  selected={level === pick}
                  disabled={props.busy}
                  onClick={() => {
                    props.onLevel(String(pick));
                  }}
                >
                  {pick}
                </Chip>
              ))}
            </div>
          </Field>
        </form>
      </div>
      <Summary
        cls={props.cls}
        ascendancy={props.ascendancy}
        name={props.name}
        level={props.levelText}
      />
    </div>
  );
}
