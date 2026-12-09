// CSS helpers for the tester. Pure (no DOM), so `node --test ui/tests` can check them.

/** `font-family` value for a family we registered ourselves: always quoted once, with a generic
 *  fallback. Build it from the name passed to `new FontFace(name, ...)`, never from `face.family`:
 *  WebKit (macOS / Tauri) returns that getter already quoted (`"My Font"`), Chrome does not, and
 *  quoting it again gives `""My Font""`, which the browser drops silently (text then falls back
 *  to the system font). */
export function fontStack(name, generic = 'sans-serif') {
  const bare = String(name).replace(/^"(.*)"$/s, '$1').replace(/["\\\n\r]/g, '');
  return `"${bare}", ${generic}`;
}
