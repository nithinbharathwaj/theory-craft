import type { Box } from "./model.ts";

export interface CullGrid {
  readonly cellSize: number;
  readonly cells: ReadonlyMap<string, readonly number[]>;
}

export const CULL_CELL_SIZE = 512;

function cellRange(min: number, max: number, cellSize: number): number[] {
  const first = Math.floor(min / cellSize);
  const last = Math.floor(max / cellSize);
  return Array.from({ length: last - first + 1 }, (_, i) => first + i);
}

function cellsOf(box: Box, cellSize: number): string[] {
  const columns = cellRange(box.minX, box.maxX, cellSize);
  return cellRange(box.minY, box.maxY, cellSize).flatMap((row) =>
    columns.map((column) => `${String(column)},${String(row)}`),
  );
}

export function buildCullGrid(boxes: readonly Box[], cellSize: number = CULL_CELL_SIZE): CullGrid {
  const cells = new Map<string, number[]>();
  boxes.forEach((box, id) => {
    for (const key of cellsOf(box, cellSize)) {
      const cell = cells.get(key);
      if (cell === undefined) cells.set(key, [id]);
      else cell.push(id);
    }
  });
  return { cellSize, cells };
}

export function queryBox(grid: CullGrid, box: Box): number[] {
  const found = new Set<number>();
  for (const key of cellsOf(box, grid.cellSize)) {
    for (const id of grid.cells.get(key) ?? []) found.add(id);
  }
  return [...found].sort((a, b) => a - b);
}
