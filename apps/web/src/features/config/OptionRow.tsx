import { CircleAlert, Info, RotateCcw } from "lucide-react";
import { type KeyboardEvent, useEffect, useId, useRef, useState } from "react";

import type { ConfigControl, ConfigValue } from "../../engine/contract.ts";
import { cx } from "../../ui/cx.ts";
import { type NumberKind, type RowView, describeValue, parseNumberEntry } from "./configModel.ts";
import styles from "./ConfigPage.module.css";

export const NUMBER_DEBOUNCE_MS = 250;

type ListItems = Extract<ConfigControl, { kind: "list" }>["items"];

interface ControlProps {
  readonly id: string;
  readonly describedBy: string | undefined;
  readonly view: RowView;
  readonly onChange: (value: ConfigValue | undefined) => void;
}

function NumberField({
  id,
  describedBy,
  view,
  onChange,
  kind,
}: ControlProps & { readonly kind: NumberKind }) {
  const { saved, defaultValue } = view.state;
  const [text, setText] = useState(saved === undefined ? "" : String(saved));
  const [seen, setSeen] = useState(saved);
  const [error, setError] = useState<string | undefined>(undefined);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const errorId = useId();
  if (saved !== seen) {
    setSeen(saved);
    const typed = parseNumberEntry(kind, text);
    if (!typed.ok || (typed.value ?? defaultValue) !== (saved ?? defaultValue)) {
      setText(saved === undefined ? "" : String(saved));
      setError(undefined);
    }
  }
  useEffect(
    () => () => {
      clearTimeout(timer.current);
    },
    [],
  );
  const change = (next: string) => {
    setText(next);
    clearTimeout(timer.current);
    const entry = parseNumberEntry(kind, next);
    setError(entry.ok ? undefined : entry.message);
    if (entry.ok) {
      timer.current = setTimeout(() => {
        onChange(entry.value);
      }, NUMBER_DEBOUNCE_MS);
    }
  };
  return (
    <span className={styles.numberField}>
      <input
        id={id}
        className={styles.number}
        inputMode={kind === "float" ? "decimal" : "numeric"}
        value={text}
        placeholder={view.state.defaultKnown ? String(defaultValue) : undefined}
        aria-invalid={error !== undefined || undefined}
        aria-describedby={cx(describedBy, error !== undefined && errorId) || undefined}
        onChange={(event) => {
          change(event.target.value);
        }}
      />
      {error !== undefined && (
        <span id={errorId} className={styles.error}>
          <CircleAlert size={12} strokeWidth={1.75} aria-hidden="true" />
          {error}
        </span>
      )}
    </span>
  );
}

function ListField({
  id,
  describedBy,
  view,
  onChange,
  items,
}: ControlProps & { readonly items: ListItems }) {
  const value = view.state.saved ?? view.state.defaultValue;
  const index = items.findIndex((item) => item.value === value);
  return (
    <select
      id={id}
      className={styles.select}
      value={String(index)}
      aria-describedby={describedBy}
      onChange={(event) => {
        onChange(items[Number(event.target.value)]?.value);
      }}
    >
      {index === -1 && <option value="-1">{String(value)}</option>}
      {items.map((item, at) => (
        <option key={String(at)} value={String(at)}>
          {item.label}
        </option>
      ))}
    </select>
  );
}

function Control(props: ControlProps & { readonly control: ConfigControl }) {
  const { id, describedBy, view, onChange, control } = props;
  switch (control.kind) {
    case "check":
      return (
        <input
          id={id}
          type="checkbox"
          className={styles.check}
          checked={(view.state.saved ?? view.state.defaultValue) === true}
          aria-describedby={describedBy}
          onChange={(event) => {
            onChange(event.target.checked);
          }}
        />
      );
    case "list":
      return <ListField {...props} items={control.items} />;
    case "text":
      return (
        <input
          id={id}
          className={styles.text}
          defaultValue={String(view.state.saved ?? view.state.defaultValue)}
          aria-describedby={describedBy}
          onBlur={(event) => {
            onChange(event.target.value);
          }}
        />
      );
    case "count":
    case "countAllowZero":
    case "integer":
    case "float":
      return <NumberField {...props} kind={control.kind} />;
    default: {
      const unreachable: never = control;
      throw new Error(`unknown control ${String(unreachable)}`);
    }
  }
}

interface OptionRowProps {
  readonly view: RowView;
  readonly onChange: (value: ConfigValue | undefined) => void;
}

export function OptionRow({ view, onChange }: OptionRowProps) {
  const id = useId();
  const helpId = useId();
  const noteId = useId();
  const { option, state } = view;
  const describedBy =
    cx(option.help !== null && helpId, view.note !== undefined && noteId) || undefined;
  const reset = () => {
    onChange(undefined);
  };
  const resetLabel = state.defaultKnown
    ? `Reset to default (${describeValue(option.control, state.defaultValue)})`
    : "Reset to default";
  const onKeyDown = (event: KeyboardEvent) => {
    if (!event.ctrlKey || event.key !== "Backspace" || !state.changed) return;
    event.preventDefault();
    reset();
  };
  return (
    <div className={cx(styles.row, view.dimmed && styles.dimmed)} onKeyDown={onKeyDown}>
      <span className={styles.labelCell}>
        <label htmlFor={id}>{option.label}</label>
        {option.help !== null && (
          <span className={styles.help}>
            <Info size={14} strokeWidth={1.5} aria-hidden="true" />
            <span id={helpId} role="tooltip" className={styles.tooltip}>
              {option.help}
            </span>
          </span>
        )}
        {view.note !== undefined && (
          <span id={noteId} className={styles.note}>
            {view.note}
          </span>
        )}
      </span>
      <span className={styles.controlCell}>
        <Control
          id={id}
          describedBy={describedBy}
          view={view}
          control={option.control}
          onChange={onChange}
        />
        <span className={styles.marker}>
          {state.changed && (
            <>
              <span className={styles.dot} aria-hidden="true" />
              <span className="visually-hidden">changed from the default</span>
            </>
          )}
        </span>
        {state.changed && (
          <button
            type="button"
            className={styles.reset}
            aria-label={resetLabel}
            title={resetLabel}
            onClick={reset}
          >
            <RotateCcw size={14} strokeWidth={1.5} aria-hidden="true" />
          </button>
        )}
      </span>
    </div>
  );
}
