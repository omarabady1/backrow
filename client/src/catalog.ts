import type { CatalogRow } from "@backrow/shared";

/** What a kind of title is called, for headings: "Movies", "Shows", or the addon's own word. */
export function kindName(type: string): string {
  const known: Record<string, string> = { movie: "Movies", series: "Shows" };
  return known[type.toLowerCase()] ?? type.charAt(0).toUpperCase() + type.slice(1);
}

/** A list's heading. Addons often call the movie list and the show list both "Popular". */
export function rowTitle(row: Pick<CatalogRow, "name" | "type">): string {
  const kind = kindName(row.type).toLowerCase();
  const says = /\b(movies?|films?|shows?|series|tv|anime)\b/i.test(row.name) || row.name.toLowerCase().includes(kind);
  return says ? row.name : `${row.name} ${kind}`;
}
