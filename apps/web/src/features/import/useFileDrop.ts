import { type DragEvent, useState } from "react";

const ACCEPTED = /\.(xml|txt)$/i;

function hasFiles(event: DragEvent): boolean {
  return event.dataTransfer.types.includes("Files");
}

export interface FileDrop {
  readonly dragging: boolean;
  readonly handlers: {
    readonly onDragEnter: (event: DragEvent) => void;
    readonly onDragOver: (event: DragEvent) => void;
    readonly onDragLeave: (event: DragEvent) => void;
    readonly onDrop: (event: DragEvent) => void;
  };
}

export function useFileDrop(enabled: boolean, onText: (text: string) => void): FileDrop {
  const [dragging, setDragging] = useState(false);
  const over = (event: DragEvent) => {
    if (!enabled || !hasFiles(event)) return;
    event.preventDefault();
    setDragging(true);
  };
  return {
    dragging,
    handlers: {
      onDragEnter: over,
      onDragOver: over,
      onDragLeave: () => {
        setDragging(false);
      },
      onDrop: (event) => {
        if (!hasFiles(event)) return;
        event.preventDefault();
        setDragging(false);
        const file = event.dataTransfer.files[0];
        if (!enabled || file === undefined || !ACCEPTED.test(file.name)) return;
        file.text().then(onText, () => undefined);
      },
    },
  };
}
