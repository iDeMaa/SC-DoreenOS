// Ship makers: the logo (or short code) for the header box, and which ones have their own skin.
// The logos are white marks from the CIG Fankit; the CSS draws them in the maker's color.

const LOGOS = import.meta.glob<string>("./logos/*.png", { eager: true, query: "?url", import: "default" });

/** Short codes for makers without a logo. Unknown makers use 3 letters. */
const CODES: Record<string, string> = {
  greycat: "GRY",
  mirai: "MRI",
};

/** The game's first word for a maker, where it isn't the name used here. */
const ALIASES: Record<string, string> = {
  roberts: "rsi",
  musashi: "misc",
};

/** Makers with a color in style.css ("Manufacturer skins"). */
const SKINS = new Set(["drake", "aegis", "anvil", "origin", "rsi", "misc", "crusader", "argo"]);

/** Wordmarks: these need a wider box than the square marks. */
const WIDE = new Set(["argo", "banu", "drake", "esperia", "origin", "rsi"]);

/** The key for a maker as the game names it: "Roberts Space Industries" is "rsi". */
export function makerKey(maker: string): string {
  const word = maker.trim().split(/\s+/)[0]?.toLowerCase() ?? "";
  return ALIASES[word] ?? word;
}

/** What goes in the header box. */
export function makerBadge(maker: string): { url?: string; wide: boolean; code: string } {
  const key = makerKey(maker);
  return { url: LOGOS[`./logos/${key}.png`], wide: WIDE.has(key), code: CODES[key] ?? key.slice(0, 3).toUpperCase() };
}

/** Tints brackets and title slashes for a maker; without a skin they stay steel. */
export function setSkin(maker: string): void {
  const key = makerKey(maker);
  if (SKINS.has(key)) document.documentElement.dataset.skin = key;
  else delete document.documentElement.dataset.skin;
}
