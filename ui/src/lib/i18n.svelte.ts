import english from "../i18n/en.json";

type Messages = Record<string, string>;
export type Key = keyof typeof english;

/** Languages the app is translated into, in their own names. */
export const LANGUAGES: Record<string, string> = {
  en: "English",
  es: "Español",
  pt: "Português",
  fr: "Français",
  de: "Deutsch",
  it: "Italiano",
  nl: "Nederlands",
  pl: "Polski",
  cs: "Čeština",
  ro: "Română",
  sv: "Svenska",
  tr: "Türkçe",
  ru: "Русский",
  uk: "Українська",
  ar: "العربية",
  fa: "فارسی",
  hi: "हिन्दी",
  bn: "বাংলা",
  id: "Bahasa Indonesia",
  vi: "Tiếng Việt",
  th: "ไทย",
  ja: "日本語",
  ko: "한국어",
  "zh-Hans": "简体中文",
  "zh-Hant": "繁體中文",
};

const RIGHT_TO_LEFT = new Set(["ar", "fa"]);
const files = import.meta.glob<{ default: Messages }>("../i18n/*.json");

const current = $state({ code: "en", messages: english as Messages });

/** The best match for the system's languages. */
export function systemLanguage(): string {
  for (const wanted of navigator.languages) {
    const [language, ...rest] = wanted.split("-");
    if (language === "zh") {
      return /hant|tw|hk|mo/i.test(rest.join("-")) ? "zh-Hant" : "zh-Hans";
    }
    if (language in LANGUAGES) return language;
  }
  return "en";
}

const HINT = "language";

/** Fetches the language of the last time while the settings are still on their way. */
export function hurryLanguage() {
  files[`../i18n/${localStorage.getItem(HINT) ?? systemLanguage()}.json`]?.();
}

export async function setLanguage(code: string | null) {
  const wanted = code && code in LANGUAGES ? code : systemLanguage();
  localStorage.setItem(HINT, wanted);
  const load = files[`../i18n/${wanted}.json`] as (typeof files)[string] | undefined;
  // English fills any gap, so a missing translation never shows a raw key.
  current.messages = load ? { ...english, ...(await load()).default } : english;
  current.code = load ? wanted : "en";
  document.documentElement.lang = current.code;
  document.documentElement.dir = RIGHT_TO_LEFT.has(current.code) ? "rtl" : "ltr";
}

export function language(): string {
  return current.code;
}

type Values = Record<string, string | number>;

function fill(template: string, values?: Values): string {
  if (!values) return template;
  return template.replace(/\{(\w+)\}/g, (whole, name) =>
    name in values ? String(values[name]) : whole,
  );
}

export function t(key: Key, values?: Values): string {
  return fill(current.messages[key] ?? key, values);
}

/** Picks `key_one`, `key_few`, `key_many` or `key_other` by the language's own plural rules. */
export function tn(key: string, count: number, values?: Values): string {
  const rule = new Intl.PluralRules(current.code).select(count);
  const template =
    current.messages[`${key}_${rule}`] ?? current.messages[`${key}_other`] ?? key;
  return fill(template, { count: number(count), ...values });
}

/** A message that may not exist, for names that come from the Rust side. */
export function maybe(key: string, fallback: string): string {
  return current.messages[key] ?? fallback;
}

export function number(value: number, digits = 0): string {
  return new Intl.NumberFormat(current.code, { maximumFractionDigits: digits }).format(value);
}

export function clock(seconds: number): string {
  const whole = Math.max(0, Math.round(seconds));
  const minutes = Math.floor(whole / 60);
  const rest = String(whole % 60).padStart(2, "0");
  if (minutes < 60) return `${minutes}:${rest}`;
  return `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, "0")}:${rest}`;
}
