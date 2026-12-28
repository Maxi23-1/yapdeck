import { number, t, tn } from "../lib/i18n.svelte";
import { rounded } from "./countdown";

const words = (seconds: number) => {
  const { unit, count } = rounded(seconds);
  return unit === "minutes" ? tn("dj.time.minutes", count) : tn("dj.time.seconds", Math.max(5, count));
};

export const takes = (seconds: number) => t("dj.mash.takes", { time: words(seconds) });
export const leftOver = (seconds: number | null) => (seconds === null ? t("dj.mash.measuring") : rounded(seconds).unit === "soon" ? t("dj.mash.soon") : t("dj.mash.left", { time: words(seconds) }));
export const percent = (value: number) => `${number(value * 100)}%`;
