// Small checks used by the routes.
// Pure function: no imports and no side effects, so it is easy to test.
export function isNonEmptyString(x) {
  return typeof x === "string" && x.trim().length > 0;
}
