import { FileUp } from "lucide-react";
import { useEffect, useEffectEvent, useState } from "react";

import styles from "./StartDropOverlay.module.css";

function carriesFiles(event: DragEvent): boolean {
  return event.dataTransfer?.types.includes("Files") ?? false;
}

/** Accept file drops anywhere in the window, showing an overlay; only the first file is passed on. */
export function StartDropOverlay({ onFile }: { readonly onFile: (file: File) => void }) {
  const [shown, setShown] = useState(false);
  const dropped = useEffectEvent(onFile);

  useEffect(() => {
    const hide = () => {
      setShown(false);
    };
    const onDragEnter = (event: DragEvent) => {
      if (carriesFiles(event)) setShown(true);
    };
    const onDragOver = (event: DragEvent) => {
      if (carriesFiles(event)) event.preventDefault();
    };
    const onDragLeave = (event: DragEvent) => {
      if (event.relatedTarget === null) hide();
    };
    const onDrop = (event: DragEvent) => {
      hide();
      if (!carriesFiles(event)) return;
      event.preventDefault();
      const file = event.dataTransfer?.files[0];
      if (file !== undefined) dropped(file);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") hide();
    };
    window.addEventListener("dragenter", onDragEnter);
    window.addEventListener("dragover", onDragOver);
    window.addEventListener("dragleave", onDragLeave);
    window.addEventListener("drop", onDrop);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("dragenter", onDragEnter);
      window.removeEventListener("dragover", onDragOver);
      window.removeEventListener("dragleave", onDragLeave);
      window.removeEventListener("drop", onDrop);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, []);

  if (!shown) return null;
  return (
    <div className={styles.overlay} aria-hidden="true">
      <FileUp className={styles.icon} size={24} strokeWidth={1.5} />
      <p className={styles.title}>Drop a .build, .json, .xml or .txt file</p>
      <p className={styles.body}>It opens on the Import screen. Nothing is uploaded.</p>
    </div>
  );
}
