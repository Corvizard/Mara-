// Grid snapping (plan 0019): a per-device toggle (like the recent colours), not part of the
// note. While it is on, moving, resizing and nudging land on a GRID-unit grid; a drag shows
// a guide line where the item's edge snapped (canvas.ts guides()); Alt places freely.

const KEY = "mara.grid";
/** Grid step, in canvas units. */
export const GRID = 20;

let on = localStorage.getItem(KEY) === "1";

export const gridOn = (): boolean => on;

export function setGrid(value: boolean): void {
  on = value;
  localStorage.setItem(KEY, value ? "1" : "0");
}

/** `v` on the grid while snapping is on, unless `free` (Alt held). */
export function snap(v: number, free = false): number {
  return on && !free ? Math.round(v / GRID) * GRID : v;
}

/** The next grid line from `v` in direction `dir` (−1 or 1): arrow keys step by line. */
export function nextLine(v: number, dir: number): number {
  return dir > 0 ? (Math.floor(v / GRID + 1e-6) + 1) * GRID : (Math.ceil(v / GRID - 1e-6) - 1) * GRID;
}
