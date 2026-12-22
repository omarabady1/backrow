// What a video or subtitle file's name says: the title, the year or episode, and which release it is.

export interface ReleaseName {
  title: string;
  year: number | null;
  season: number | null;
  /** The episode within its season; within the whole show when no season is named, as anime files count. */
  episode: number | null;
  /** Named the way anime releases are: "[Group] Title - 05". */
  isAnime: boolean;
}

const QUALITY =
  /\b(2160p|1080p|720p|576p|540p|480p|4k|uhd|web[- ]?dl|web[- ]?rip|web|blu[- ]?ray|bd[- ]?rip|br[- ]?rip|hd[- ]?rip|hdtv|dvd[- ]?rip|remux|x264|x265|h ?264|h ?265|hevc)\b/i;
const EPISODE_MARKS = [
  /\bS(\d{1,2}) ?-? ?E(\d{1,4})(?!\d)/i,
  /\b(\d{1,2})x(\d{2,4})\b/i,
  /\bSeason (\d{1,2}) ?-? ?Episode (\d{1,4})\b/i,
];
/** "- 05", "- 05v2", "E1071", "EP 12", "Episode 12", "#12" */
const NUMBER_ALONE = /(?:(?:^| )- ?|\bEp?(?:isode)? ?|#)(\d{1,4})(?:v\d)?(?= |$)/i;

/**
 * Reads a file name:
 * "Dune.Part.Two.2024.2160p.WEB-DL.mkv" is Dune Part Two (2024),
 * "[SubsPlease] Sousou no Frieren - 05 (1080p) [A1B2C3D4].mkv" is Sousou no Frieren, episode 5.
 */
export function parseReleaseName(fileName: string): ReleaseName {
  const base = (fileName.split(/[\\/]/).pop() ?? fileName).replace(/\.(?!\d+$)[a-z0-9]{2,4}$/i, "");
  const group = /^\s*\[[^\]]*\]/.exec(base);
  const isAnime = group !== null && base.length > group[0].length;
  const words = tidy((isAnime ? base.slice(group[0].length) : base).replace(/[._]+/g, " ").replace(/[[\](){}]/g, " "));

  for (const mark of EPISODE_MARKS) {
    const m = mark.exec(words);
    if (m) return { ...titleAndYear(words.slice(0, m.index)), season: Number(m[1]), episode: Number(m[2]), isAnime };
  }

  // The year is the last 19xx or 20xx that isn't the first word (a film may be called "1917").
  const year = [...words.matchAll(/\b(19\d\d|20\d\d)\b/g)].filter((m) => m.index > 0).at(-1);
  const quality = QUALITY.exec(words);
  const end = Math.min(year?.index ?? words.length, quality?.index ?? words.length);
  const before = words.slice(0, end).trimEnd();
  const number = NUMBER_ALONE.exec(before) ?? (isAnime ? / (\d{2,4})(?:v\d)?$/.exec(before) : null);
  if (number) return { ...titleAndSeason(before.slice(0, number.index)), episode: Number(number[1]), isAnime };
  if (year) return { title: tidy(words.slice(0, year.index)), year: Number(year[1]), season: null, episode: null, isAnime };
  return { title: tidy(before), year: null, season: null, episode: null, isAnime };
}

/** "The Last of Us 2023" → The Last of Us (2023). */
function titleAndYear(text: string): { title: string; year: number | null } {
  const m = /^(.+?) (19\d\d|20\d\d)[ -]*$/.exec(text);
  return m ? { title: tidy(m[1]!), year: Number(m[2]) } : { title: tidy(text), year: null };
}

/** "Jujutsu Kaisen 2nd Season" → Jujutsu Kaisen, season 2. */
function titleAndSeason(text: string): { title: string; year: number | null; season: number | null } {
  const m = /^(.+?) (?:(\d{1,2})(?:st|nd|rd|th) Season|Season (\d{1,2})|S(\d{1,2}))[ -]*$/i.exec(text);
  return { ...titleAndYear(m ? m[1]! : text), season: m ? Number(m[2] ?? m[3] ?? m[4]) : null };
}

function tidy(text: string): string {
  return text.replace(/\s+/g, " ").replace(/[\s-]+$/, "").trim();
}

/** "Severance S02E04", "Frieren episode 5", "Dune Part Two (2024)" */
export function releaseLabel({ title, year, season, episode }: ReleaseName): string {
  if (episode === null) return year ? `${title} (${year})` : title;
  return `${title} ${season === null ? `episode ${episode}` : episodeLabel(season, episode)}`.trim();
}

export const episodeLabel = (season: number, episode: number): string =>
  `S${String(season).padStart(2, "0")}E${String(episode).padStart(2, "0")}`;

const SOURCES = {
  disc: /\b(blu[- ]?ray|bd[- ]?rip|br[- ]?rip|bd[- ]?remux|bd)\b/i,
  web: /\b(web[- ]?dl|web[- ]?rip|web|amzn|atvp|dsnp|hmax|crunchyroll|subsplease|horriblesubs|erai[- ]raws)\b/i,
  tv: /\b(hdtv|pdtv|dsr)\b/i,
  dvd: /\bdvd([- ]?rip)?\b/i,
};

const sourceOf = (name: string) => Object.values(SOURCES).findIndex((s) => s.test(name));

/** "[Group] …" in front, or "…-GROUP" at the end. */
function groupOf(name: string): string | null {
  const m = /^\s*\[([^\]]+)\]/.exec(name) ?? /[^\s-]-([a-z0-9]{2,20})(?:\[[^\]]*\])?(?:\.[a-z0-9]{2,4})?$/i.exec(name);
  const group = m?.[1]!.trim().toLowerCase();
  return group && !/^(dl|rip|ray)$/.test(group) ? group : null;
}

/**
 * How likely subtitles timed for one release fit another: the same group is best, then the same
 * kind of source, since a disc and a TV recording start and break at different moments.
 */
export function releaseFit(video: string, subtitles: string): number {
  const clean = (name: string) => name.replace(/[._]+/g, " ");
  const group = groupOf(video);
  const [a, b] = [sourceOf(clean(video)), sourceOf(clean(subtitles))];
  let fit = 0;
  if (group && ` ${subtitles.toLowerCase().replace(/[^a-z0-9]+/g, " ")} `.includes(` ${group.replace(/[^a-z0-9]+/g, " ").trim()} `)) fit += 4;
  if (a >= 0 && b >= 0) fit += a === b ? 2 : -1;
  return fit;
}
