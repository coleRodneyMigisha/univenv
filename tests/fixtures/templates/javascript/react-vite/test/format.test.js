// Smoke test: formatTitle tidies up spacing and capitalises each word.
import { test } from "node:test";
import assert from "node:assert/strict";
import { formatTitle } from "../src/lib/format.js";

test("formatTitle capitalises each word", () => {
  assert.equal(formatTitle("  my   study app "), "My Study App");
});
