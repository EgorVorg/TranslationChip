import assert from "node:assert/strict";
import test from "node:test";

import { horizontalAlignment } from "../src/lib/overlay-layout.ts";

test("left presets align content to the left edge of the overlay window", () => {
  assert.equal(horizontalAlignment("bottom_left"), "left");
  assert.equal(horizontalAlignment("top_left"), "left");
});

test("right presets align content to the right edge of the overlay window", () => {
  assert.equal(horizontalAlignment("bottom_right"), "right");
  assert.equal(horizontalAlignment("top_right"), "right");
});

test("center presets center content in the overlay window", () => {
  assert.equal(horizontalAlignment("bottom_center"), "center");
  assert.equal(horizontalAlignment("top_center"), "center");
});
