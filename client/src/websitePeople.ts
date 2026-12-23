// The people on the website, seen from behind: heads, the rooms they watch from, and what they say.

const INK = "#2a070b";
const RED = "#c81e27";
const PINK = "#ffd3cd";
const DEEP = "#7d0f17";
const MID = "#e0444b";
const WHITE = "#fff";
const BLUSH = "#ffb3a8";

const CURLS = Array.from({ length: 9 }, (_, i) => {
  const angle = Math.PI * (0.86 + i * 0.16);
  const x = 100 + Math.cos(angle) * 30;
  const y = 42 + Math.sin(angle) * 28;
  return `M${(x - 14).toFixed(1)} ${y.toFixed(1)} a14 14 0 1 1 28 0 a14 14 0 1 1 -28 0z`;
}).join(" ");

/** Heads, drawn on a 200 wide square with the neck at about y 80. */
const HEADS = {
  short: "M100 6 a32 34 0 0 1 32 34 q0 24 -14 40 h-36 q-14 -16 -14 -40 a32 34 0 0 1 32 -34z",
  bun: "M100 16 a30 32 0 0 1 30 32 q0 18 -12 32 h-36 q-12 -14 -12 -32 a30 32 0 0 1 30 -32z M83 10 a17 15 0 1 1 34 0 a17 15 0 1 1 -34 0z",
  bob: "M100 8 a38 36 0 0 1 40 38 q2 20 -4 36 h-72 q-6 -16 -4 -36 a38 36 0 0 1 40 -38z",
  curly: `M70 42 h60 q0 24 -14 38 h-32 q-14 -14 -14 -38z M68 42 a32 32 0 0 1 64 0z ${CURLS}`,
  headphones:
    "M100 14 a30 32 0 0 1 30 32 q0 20 -12 34 h-36 q-12 -14 -12 -34 a30 32 0 0 1 30 -32z M61 46 a39 40 0 0 1 78 0 h-9 a30 32 0 0 0 -60 0z M56 40 q0 -6 6 -6 h10 v32 h-10 q-6 0 -6 -6z M128 34 h10 q6 0 6 6 v20 q0 6 -6 6 h-10z",
  scarf: "M100 4 a36 38 0 0 1 36 40 q2 24 14 42 h-100 q12 -18 14 -42 a36 38 0 0 1 36 -40z",
  ponytail:
    "M100 8 a31 33 0 0 1 31 33 q0 22 -13 39 h-36 q-13 -17 -13 -39 a31 33 0 0 1 31 -33z M120 14 q34 -10 42 24 q4 24 -10 44 q-2 -26 -24 -38z",
};

const SHOULDERS = "M44 150 q0 -62 40 -72 h32 q40 10 40 72z";

export interface Shape {
  d: string;
  fill: string;
  transform?: string;
}

const person = (d: string, x: number, y: number, scale: number): Shape => ({
  d,
  fill: INK,
  transform: `translate(${x} ${y}) scale(${scale})`,
});

export interface Home {
  /** Where they watch from, as in "Paused from the sofa". */
  place: string;
  wall: string;
  floor: string;
  /** The second of the film their chat message belongs to. */
  saysAt: number;
  says: string;
  shapes: Shape[];
}

export const HOMES: Home[] = [
  {
    place: "sofa",
    wall: PINK,
    floor: MID,
    saysAt: 31,
    says: "Make a wish!",
    shapes: [
      person(HEADS.scarf, 44, 98, 0.76),
      person(HEADS.short, 126, 92, 0.78),
      { d: "M44 240 v-66 q0 -18 18 -18 h196 q18 0 18 18 v66z", fill: RED },
      { d: "M62 240 v-52 q0 -10 10 -10 h84 v62z M164 240 v-62 h84 q10 0 10 10 v52z", fill: MID },
      { d: "M26 240 v-48 q0 -14 14 -14 h8 q14 0 14 14 v48z M258 240 v-48 q0 -14 14 -14 h8 q14 0 14 14 v48z", fill: DEEP },
    ],
  },
  {
    place: "bed",
    wall: RED,
    floor: DEEP,
    saysAt: 5,
    says: "Look at that sky",
    shapes: [
      { d: "M94 160 q0 -14 14 -14 h104 q14 0 14 14 v40 h-132z", fill: WHITE },
      person(HEADS.bun, 86, 94, 0.74),
      { d: "M66 240 v-60 q0 -10 10 -10 h168 q10 0 10 10 v60z", fill: PINK },
      {
        d: "M84 184 h12 v56 h-12z M112 184 h12 v56 h-12z M140 184 h12 v56 h-12z M168 184 h12 v56 h-12z M196 184 h12 v56 h-12z M224 184 h12 v56 h-12z",
        fill: MID,
      },
      { d: "M54 240 v-74 a9 9 0 1 1 14 0 v74z M252 240 v-74 a9 9 0 1 1 14 0 v74z", fill: WHITE },
    ],
  },
  {
    place: "beanbag",
    wall: DEEP,
    floor: INK,
    saysAt: 20,
    says: "Is that a fox?",
    shapes: [
      person(HEADS.headphones, 84, 86, 0.78),
      { d: "M70 240 q-22 -66 46 -88 q42 -12 82 0 q72 24 48 88z", fill: MID },
      { d: "M104 240 q-16 -44 22 -62 q32 -12 62 0 q42 18 28 62z", fill: "#ed6e72" },
    ],
  },
  {
    place: "bath",
    wall: WHITE,
    floor: PINK,
    saysAt: 44,
    says: "Pause, bubbles in my eye",
    shapes: [
      person(HEADS.curly, 88, 88, 0.72),
      { d: "M58 162 h204 q12 0 10 12 l-12 42 q-4 14 -20 14 h-160 q-16 0 -20 -14 l-12 -42 q-2 -12 10 -12z", fill: RED },
      { d: "M52 154 h216 q8 0 8 7 q0 7 -8 7 h-216 q-8 0 -8 -7 q0 -7 8 -7z", fill: DEEP },
      { d: "M84 228 h22 l-8 12 h-10z M214 228 h22 l-4 12 h-10z", fill: DEEP },
      {
        d: "M70 150 a14 14 0 1 0 28 0z M92 146 a18 18 0 1 0 36 0z M196 148 a16 16 0 1 0 32 0z M220 152 a12 12 0 1 0 24 0z M74 152 a14 14 0 0 1 28 0z M94 152 a18 17 0 0 1 36 0z M192 152 a17 17 0 0 1 34 0z M220 152 a12 12 0 0 1 24 0z",
        fill: BLUSH,
      },
    ],
  },
  {
    place: "armchair",
    wall: MID,
    floor: DEEP,
    saysAt: 52,
    says: "Who is the fox?",
    shapes: [
      person(HEADS.bob, 92, 88, 0.7),
      { d: "M92 240 v-74 q0 -26 28 -26 h84 q28 0 28 26 v74z", fill: PINK },
      { d: "M116 240 v-68 q0 -10 10 -10 h72 q10 0 10 10 v68z", fill: BLUSH },
      { d: "M78 240 v-44 q0 -12 12 -12 h8 q12 0 12 12 v44z M214 240 v-44 q0 -12 12 -12 h8 q12 0 12 12 v44z", fill: DEEP },
      // the cat on the arm
      {
        d: "M216 184 q-6 -28 10 -36 l-2 -16 l10 8 h8 l10 -8 l-2 16 q14 8 8 36z M254 184 q18 2 14 26 q-2 8 -8 4 q4 -16 -10 -20z",
        fill: INK,
      },
    ],
  },
  {
    place: "floor",
    wall: PINK,
    floor: RED,
    saysAt: 13,
    says: "Never late, that train",
    shapes: [
      person(SHOULDERS, 60, 92, 0.98),
      person(HEADS.ponytail, 60, 84, 0.98),
      { d: "M88 226 h142 v14 h-142z", fill: DEEP },
      // the popcorn
      { d: "M236 192 h44 l-7 48 h-30z", fill: WHITE },
      { d: "M242 192 h8 l1 48 h-4z M258 192 h8 l-3 48 h-5z", fill: RED },
      { d: "M236 192 a10 10 0 0 1 12 -13 a11 11 0 0 1 20 0 a10 10 0 0 1 12 13z", fill: WHITE },
    ],
  },
];

/** The row of cinema seats at the bottom, all taken. */
export const SEATS = [
  { head: HEADS.short, says: "Shh, it’s starting" },
  { head: HEADS.bun, says: "Who has the popcorn?" },
  { head: HEADS.scarf, says: "Down in front!" },
  { head: HEADS.curly, says: "Pause, pizza’s here" },
  { head: HEADS.headphones, says: "Wait, was that a fox?" },
  { head: HEADS.ponytail, says: "One more episode?" },
];
