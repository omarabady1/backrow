import { memo, useEffect, useState } from "react";

// The website's film: a short drawn loop (a night train, the moon, a fox) instead of real film
// stills. It is drawn once, as #film, and every screen on the page shows that same drawing, so
// they are in sync by construction.

/** How long the loop is, and where it stands when the page opens. */
const LOOP_SECONDS = 60;
export const FIRST_SECOND = 22;

type Rgb = [number, number, number];
/** The sky through the loop: when, its colour at the top, and at the horizon. */
const SKY: [number, Rgb, Rgb][] = [
  [0, [14, 5, 8], [196, 34, 43]],
  [0.3, [8, 3, 5], [158, 25, 36]],
  [0.7, [12, 4, 7], [210, 40, 48]],
  [1, [14, 5, 8], [196, 34, 43]],
];

const mix = (a: Rgb, b: Rgb, amount: number): Rgb => [
  Math.round(a[0] + (b[0] - a[0]) * amount),
  Math.round(a[1] + (b[1] - a[1]) * amount),
  Math.round(a[2] + (b[2] - a[2]) * amount),
];
const css = (c: Rgb) => `rgb(${c.join(",")})`;

/** Where everything in the film is at a moment of the loop. */
function filmAt(t: number) {
  const p = t / LOOP_SECONDS;
  const next = SKY.findIndex(([at]) => at > p);
  const [fromAt, fromTop, fromLow] = SKY[next - 1]!;
  const [toAt, toTop, toLow] = SKY[next]!;
  const k = (p - fromAt) / (toAt - fromAt);
  const top = mix(fromTop, toTop, k);
  const low = mix(fromLow, toLow, k);
  const star = (t - 30) / 3;
  const foxDown = t < 17 ? 34 : t < 19 ? 34 - (t - 17) * 17 : t < 48 ? 0 : Math.min(34, (t - 48) * 17);
  return {
    top: css(top),
    low: css(low),
    far: css(mix(low, top, 0.55)),
    mid: css(mix(mix(low, top, 0.8), [20, 12, 24], 0.35)),
    stone: css(mix(top, [24, 14, 24], 0.42)),
    stars: Math.min(1, p * 5, (1 - p) * 5),
    moonX: 50 + p * 210,
    moonY: 58 - Math.sin(p * Math.PI) * 26,
    train: `translate(${((t + 24.3) % 30) * 19 - 230} 0)`,
    fox: `translate(0 ${foxDown - 7})`,
    shootingStar: star > 0 && star < 1 ? Math.sin(star * Math.PI) : 0,
    shootingStarAt: `translate(${260 - star * 150} ${14 + star * 50})`,
  };
}

/**
 * Plays the film, and says when a new second starts. Only this drawing changes with every frame;
 * the rest of the page changes once a second. It stands still for people who asked for less motion.
 */
export const Film = memo(function Film({ playing, onSecond }: { playing: boolean; onSecond: (second: number) => void }) {
  const [t, setT] = useState(FIRST_SECOND);

  useEffect(() => {
    if (!playing) return;
    const lessMotion = matchMedia("(prefers-reduced-motion: reduce)");
    let last = performance.now();
    let frame = requestAnimationFrame(function step(now) {
      frame = requestAnimationFrame(step);
      const passed = (now - last) / 1000;
      if (passed < 0.04) return; // 25 pictures a second is plenty
      last = now;
      // A tab that was in the background picks up where it left off.
      if (!lessMotion.matches) setT((was) => (was + Math.min(passed, 0.25)) % LOOP_SECONDS);
    });
    return () => cancelAnimationFrame(frame);
  }, [playing]);

  const second = Math.floor(t);
  useEffect(() => onSecond(second), [second, onSecond]);

  const f = filmAt(t);
  return (
    <svg width="0" height="0" aria-hidden="true" className="site-film">
      <defs>
        <linearGradient id="film-sky" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor={f.top} />
          <stop offset="1" stopColor={f.low} />
        </linearGradient>
        {/* what the screens throw on the walls */}
        <radialGradient id="film-glow">
          <stop offset="0.2" stopColor="#c81e27" stopOpacity="0.34" />
          <stop offset="1" stopColor="#c81e27" stopOpacity="0" />
        </radialGradient>
        <clipPath id="film-frame">
          <rect width="320" height="180" />
        </clipPath>
        <g id="film" clipPath="url(#film-frame)">
          <rect width="320" height="180" fill="url(#film-sky)" />
          <g fill="#fff" opacity={f.stars}>
            <circle cx="30" cy="22" r="1" />
            <circle cx="72" cy="48" r=".8" />
            <circle cx="118" cy="16" r="1.1" />
            <circle cx="171" cy="38" r=".8" />
            <circle cx="214" cy="14" r="1" />
            <circle cx="262" cy="44" r="1.1" />
            <circle cx="296" cy="20" r=".8" />
            <circle cx="142" cy="60" r=".7" />
          </g>
          <path d="M0 0 L46 -17 L46 -15 Z" fill="#fff" opacity={f.shootingStar} transform={f.shootingStarAt} />
          <circle cx={f.moonX} cy={f.moonY} r="21" fill="#fff" opacity=".16" />
          <circle cx={f.moonX} cy={f.moonY} r="15" fill="#fff" />
          <path
            d="M0 112 C30 84 52 92 78 74 C98 60 116 92 146 88 C176 84 190 52 222 66 C252 80 270 98 320 82 L320 180 L0 180 Z"
            fill={f.far}
          />
          <path
            d="M0 134 C40 110 86 124 128 114 C178 102 210 128 250 116 C282 108 300 112 320 104 L320 180 L0 180 Z"
            fill={f.mid}
          />
          <g transform={f.train}>
            <g fill="#fff">
              <circle cx="196" cy="86" r="5" opacity=".5" />
              <circle cx="183" cy="79" r="7" opacity=".36" />
              <circle cx="165" cy="73" r="9" opacity=".24" />
              <circle cx="142" cy="68" r="11" opacity=".14" />
            </g>
            <path
              d="M0 100 h40 v17 h-40z M44 100 h40 v17 h-40z M88 100 h40 v17 h-40z M132 100 h26 v17 h-26z M160 98 h16 v7 h20 v-8 h6 v8 h4 q6 2 6 12 h-52z"
              fill="#080304"
            />
            <path
              d="M4 104 h8 v6 h-8z M16 104 h8 v6 h-8z M28 104 h8 v6 h-8z M48 104 h8 v6 h-8z M60 104 h8 v6 h-8z M72 104 h8 v6 h-8z M92 104 h8 v6 h-8z M104 104 h8 v6 h-8z M116 104 h8 v6 h-8z M164 101 h8 v5 h-8z"
              fill="#ffd3cd"
            />
            <path d="M212 109 l60 -7 v18z" fill="#ffd3cd" opacity=".28" />
          </g>
          <path
            d="M0 118 h320 v62 h-320z M12 180 v-34 a16 16 0 0 1 32 0 v34z M56 180 v-34 a16 16 0 0 1 32 0 v34z M100 180 v-34 a16 16 0 0 1 32 0 v34z M144 180 v-34 a16 16 0 0 1 32 0 v34z M188 180 v-34 a16 16 0 0 1 32 0 v34z M232 180 v-34 a16 16 0 0 1 32 0 v34z M276 180 v-34 a16 16 0 0 1 32 0 v34z"
            fill={f.stone}
            fillRule="evenodd"
          />
          <g transform={f.fox}>
            <path
              d="M243 160 q-3 -16 6 -20 l-1 -9 l6 5 h5 l6 -5 l-1 10 q-2 6 -5 7 q4 6 3 12 q10 -1 12 -10 q4 14 -8 16 h-20z"
              fill="#fff"
            />
            <path d="M250 144 l6 5 l6 -5 q-1 6 -6 7 q-5 -1 -6 -7z" fill="#ff9d95" />
          </g>
          <path d="M0 164 C60 148 120 172 180 160 C232 150 280 152 320 160 L320 180 L0 180 Z" fill="#080304" />
        </g>
      </defs>
    </svg>
  );
});
