import assert from "node:assert/strict";
import { clampBox, moveBox, resizeBox } from "../src/lib/caption-box.ts";

const bounds = {
  monitor_width: 1920,
  monitor_height: 1080,
  margin: 24,
  min_width: 320,
  min_height: 80,
};
const base = { x: 360, y: 816, width: 1200, height: 240 };

assert.deepEqual(
  clampBox({ x: -100, y: 2000, width: 500, height: 10 }, bounds),
  { x: 24, y: 976, width: 500, height: 80 },
);
assert.deepEqual(
  moveBox(base, -500, 500, bounds),
  { x: 24, y: 816, width: 1200, height: 240 },
);
assert.deepEqual(
  resizeBox(base, 1000, 1000, bounds),
  { x: 360, y: 816, width: 1536, height: 240 },
);
assert.deepEqual(
  resizeBox(base, -10000, -10000, bounds),
  { x: 360, y: 816, width: 320, height: 80 },
);
console.log("caption-box tests passed");
