/** Horizontal edge the overlay content aligns to for a position preset. */
export type OverlayHorizontalAlignment = "left" | "center" | "right";

/**
 * Maps an overlay position preset to the horizontal alignment of its content
 * inside the overlay window. The window itself is anchored by the backend, so
 * left and right presets need the content to hug the matching edge.
 */
export function horizontalAlignment(position: string): OverlayHorizontalAlignment {
  if (position.endsWith("_left")) return "left";
  if (position.endsWith("_right")) return "right";
  return "center";
}
