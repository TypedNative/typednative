/**
 * Helpers for the `typednative-doc:` virtual document served by the language
 * server (Phase 56 rev 49). The URI is `typednative-doc:/diagnostics/<CODE>`.
 */
export function explainCodeFromPath(path: string): string {
  const segments = path.split("/").filter((segment) => segment.length > 0);
  return segments.length === 0 ? "" : segments[segments.length - 1];
}
