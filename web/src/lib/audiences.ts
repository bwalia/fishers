/// Who the audience pages are for, and the order they are offered in. In one
/// place because the top bar, the pages and the sitemap all list them.
export const AUDIENCES = ["clubs", "captains", "scorers", "players"] as const;

export type Audience = (typeof AUDIENCES)[number];

export const isAudience = (v: string): v is Audience => (AUDIENCES as readonly string[]).includes(v);
