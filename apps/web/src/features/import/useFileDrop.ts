import { type DragEvent, useRef, useState } from "react";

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

/**
 * Track a file being dragged over an element and pass the dropped file to `onFile`.
 * Only the first file is used, and only if its name matches the accepted extensions.
 */
export function useFileDrop(enabled: boolean, onFile: (file: File) => void): FileDrop {
  const [dragging, setDragging] = useState(false);
  const depth = useRef(0);
  const accepts = (event: DragEvent) => {
    if (!enabled || !hasFiles(event)) return false;
    event.preventDefault();
    return true;
  };
  return {
    dragging,
    handlers: {
      onDragEnter: (event) => {
        if (!accepts(event)) return;
        depth.current += 1;
        setDragging(true);
      },
      onDragOver: (event) => {
        accepts(event);
      },
      onDragLeave: () => {
        depth.current = Math.max(0, depth.current - 1);
        if (depth.current === 0) setDragging(false);
      },
      onDrop: (event) => {
        depth.current = 0;
        setDragging(false);
        if (!hasFiles(event)) return;
        event.preventDefault();
        const file = event.dataTransfer.files[0];
        if (enabled && file !== undefined && ACCEPTED.test(file.name)) onFile(file);
      },
    },
  };
}
