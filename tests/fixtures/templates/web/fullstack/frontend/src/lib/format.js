// Turn "hello   there world" into "Hello There World".
// Pure function: no imports and no side effects, so it is easy to test.
export function formatTitle(s) {
  return String(s)
    .trim()
    .split(/\s+/)
    .filter(Boolean)
    .map((word) => word[0].toUpperCase() + word.slice(1).toLowerCase())
    .join(" ");
}
