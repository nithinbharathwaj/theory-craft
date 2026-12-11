import { CircleAlert } from "lucide-react";
import { type SubmitEvent, type RefObject, useId } from "react";

import type { ClassInfo } from "../../engine/contract.ts";
import type { ArtSubject } from "../../ui/art/manifest.ts";
import { ArtCredit } from "../../ui/art/ArtCredit.tsx";
import { Banner } from "../../ui/Banner.tsx";
import { Button } from "../../ui/Button.tsx";
import { cx } from "../../ui/cx.ts";
import { ArtOptionCard, type ArtOptionFace } from "../../ui/flow/ArtOptionCard.tsx";
import { Skeleton } from "../../ui/Skeleton.tsx";
import { attributeLine, slug } from "./flowState.ts";
import styles from "./NewBuildFlow.module.css";
import type { ClassList } from "./useClasses.ts";

export interface ChoiceOption {
  readonly value: string;
  readonly title: string;
  readonly label: string;
  readonly face: ArtOptionFace;
}

/** Build one choice per class, valued by the class slug. */
export function classOptions(classes: readonly ClassInfo[]): readonly ChoiceOption[] {
  return classes.map((cls) => {
    const line = attributeLine(cls);
    return {
      value: slug(cls.name),
      title: cls.name,
      label: `${cls.name}. ${line.focus}. ${line.spoken}.`,
      face: {
        kind: "art",
        subject: { kind: "class", name: cls.name },
        focus: line.focus,
        detail: line.parts.map((part, index) => (
          <span key={part.short}>
            {index > 0 && " · "}
            {part.top ? (
              <strong>{`${part.short} ${String(part.value)}`}</strong>
            ) : (
              `${part.short} ${String(part.value)}`
            )}
          </span>
        )),
      },
    };
  });
}

/** Build one choice per ascendancy of `cls`, then a "later" choice to start without one. */
export function ascendancyOptions(cls: ClassInfo): readonly ChoiceOption[] {
  const later = "Start without one. You can add it from the build.";
  return [
    ...cls.ascendancies.map((asc): ChoiceOption => {
      const caption =
        asc.replaces === null ? `${cls.name} ascendancy` : `Alternative form of ${asc.replaces}`;
      const subject: ArtSubject = {
        kind: "ascendancy",
        internalId: asc.internalId,
        name: asc.name,
      };
      return {
        value: slug(asc.name),
        title: asc.name,
        label: `${asc.name}. ${caption}.`,
        face: { kind: "art", subject, detail: caption },
      };
    }),
    {
      value: "later",
      title: "Decide later",
      label: `Decide later. ${later}`,
      face: { kind: "later", caption: later },
    },
  ];
}

interface ChoiceStepProps {
  readonly formId: string;
  readonly legend: string;
  readonly error: string | undefined;
  readonly list: ClassList;
  readonly options: readonly ChoiceOption[];
  readonly selected: string | undefined;
  readonly firstRadio: RefObject<HTMLFieldSetElement | null>;
  readonly onSelect: (value: string) => void;
  readonly onSubmit: (value: string | undefined) => void;
  readonly onRetry: () => void;
}

export function ChoiceStep({ firstRadio, ...props }: ChoiceStepProps) {
  const errorId = useId();
  const submit = (event: SubmitEvent) => {
    event.preventDefault();
    props.onSubmit(props.selected);
  };
  if (props.list.status === "failed") {
    return (
      <Banner
        tone="error"
        title="Couldn't load the class list."
        actions={<Button onClick={props.onRetry}>Try again</Button>}
      >
        Check your connection, then try again.
      </Banner>
    );
  }
  if (props.list.status === "loading") {
    return (
      <div className={styles.grid} aria-busy="true">
        <span className="visually-hidden">Loading classes…</span>
        {Array.from({ length: 8 }, (_, index) => (
          <span key={index} className={styles.cardSkeleton}>
            <Skeleton shape="block" width="100%" height="100%" />
          </span>
        ))}
      </div>
    );
  }
  return (
    <form id={props.formId} onSubmit={submit} noValidate>
      <fieldset
        ref={firstRadio}
        className={styles.grid}
        aria-invalid={props.error !== undefined || undefined}
        aria-describedby={props.error === undefined ? undefined : errorId}
      >
        <legend className="visually-hidden">{props.legend}</legend>
        {props.options.map((option, index) => (
          <ArtOptionCard
            key={option.value}
            name={props.formId}
            value={option.value}
            checked={props.selected === option.value}
            title={option.title}
            label={option.label}
            face={option.face}
            index={index}
            onSelect={props.onSelect}
            onConfirm={(value) => {
              props.onSubmit(value);
            }}
          />
        ))}
      </fieldset>
      {props.error !== undefined && (
        <p id={errorId} className={styles.error}>
          <CircleAlert size={16} strokeWidth={1.5} aria-hidden="true" />
          {props.error}
        </p>
      )}
      <ArtCredit where="steps" className={cx(styles.credit)} />
    </form>
  );
}
