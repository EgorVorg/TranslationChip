/** A caption box in logical pixels relative to its monitor's top-left corner. */
export interface BoxRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** Limits the caption box is clamped to inside its monitor. */
export interface BoxBounds {
  monitor_width: number;
  monitor_height: number;
  margin: number;
  min_width: number;
  min_height: number;
}

interface UsableArea {
  width: number;
  height: number;
  minWidth: number;
  minHeight: number;
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), max);
}

/**
 * Space the caption box may occupy on its monitor and the smallest size it may
 * shrink to. The minimum also shrinks on monitors smaller than itself.
 */
function usableArea(bounds: BoxBounds): UsableArea {
  const width = Math.max(0, bounds.monitor_width - 2 * bounds.margin);
  const height = Math.max(0, bounds.monitor_height - 2 * bounds.margin);
  return {
    width,
    height,
    minWidth: Math.min(bounds.min_width, width),
    minHeight: Math.min(bounds.min_height, height),
  };
}

/**
 * Clamps a box to the usable area of its monitor.
 *
 * Width and height are clamped first, then the coordinates, so the box always
 * stays at least `margin` away from every monitor edge when there is room.
 */
export function clampBox(box: BoxRect, bounds: BoxBounds): BoxRect {
  const { width: availableWidth, height: availableHeight, minWidth, minHeight } =
    usableArea(bounds);
  const width = clamp(box.width, minWidth, availableWidth);
  const height = clamp(box.height, minHeight, availableHeight);
  const maxX = Math.max(bounds.margin, bounds.monitor_width - bounds.margin - width);
  const maxY = Math.max(bounds.margin, bounds.monitor_height - bounds.margin - height);
  return {
    x: clamp(box.x, bounds.margin, maxX),
    y: clamp(box.y, bounds.margin, maxY),
    width,
    height,
  };
}

/** Moves a box by `dx`/`dy` logical pixels and clamps it to its monitor. */
export function moveBox(
  box: BoxRect,
  dx: number,
  dy: number,
  bounds: BoxBounds,
): BoxRect {
  return clampBox({ ...box, x: box.x + dx, y: box.y + dy }, bounds);
}

/**
 * Resizes a box by `dw`/`dh` logical pixels, keeping its top-left corner
 * fixed. Width and height additionally cannot make the box cross the right or
 * bottom monitor margin, and never go below the usable minimum.
 */
export function resizeBox(
  box: BoxRect,
  dw: number,
  dh: number,
  bounds: BoxBounds,
): BoxRect {
  const { width: availableWidth, height: availableHeight, minWidth, minHeight } =
    usableArea(bounds);
  const widthLimit = Math.min(
    availableWidth,
    bounds.monitor_width - bounds.margin - box.x,
  );
  const heightLimit = Math.min(
    availableHeight,
    bounds.monitor_height - bounds.margin - box.y,
  );
  return {
    x: box.x,
    y: box.y,
    width: clamp(box.width + dw, minWidth, Math.max(minWidth, widthLimit)),
    height: clamp(box.height + dh, minHeight, Math.max(minHeight, heightLimit)),
  };
}
