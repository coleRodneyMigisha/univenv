// Smoke test: isNonEmptyString accepts real text and rejects blanks and non-strings.
import { test } from "node:test";
import assert from "node:assert/strict";
import { isNonEmptyString } from "../src/lib/validate.js";

test("isNonEmptyString accepts text and rejects blanks", () => {
  assert.equal(isNonEmptyString("hi"), true);
  assert.equal(isNonEmptyString("   "), false);
  assert.equal(isNonEmptyString(42), false);
});
