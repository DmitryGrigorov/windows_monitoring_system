// UI language. Strings are written inline as pairs: L("Русский", "English").
// The root component calls setLang() from config and remounts on change, so
// every L() call re-evaluates.

export type Lang = "ru" | "en";

/** Default until the user picks one in Settings. */
export const SYSTEM_LANG: Lang = "ru";

let lang: Lang = SYSTEM_LANG;

export function setLang(l: Lang) {
  lang = l === "en" ? "en" : "ru";
}

export function getLang(): Lang {
  return lang;
}

export const isEn = () => lang === "en";

/** Pick the string for the current language. */
export function L(ru: string, en: string): string {
  return lang === "en" ? en : ru;
}

/** Status strings produced by the backend (always English there). */
const BACKEND_RU: Record<string, string> = {
  "Waiting for a 3D application…": "Ожидание 3D-приложения…",
  "RTSS via AIDA64": "RTSS через AIDA64",
  "Access denied — try running as Administrator": "Доступ запрещён — запустите от администратора",
  "Process has no windows — use Terminate": "У процесса нет окон — используйте «Завершить»",
};

export function tb(s: string | null | undefined): string {
  if (!s) return "";
  if (lang === "en") return s;
  if (BACKEND_RU[s]) return BACKEND_RU[s];
  if (s === "AIDA64 not found: put it into the aida folder next to Material HUD or set the path") return "AIDA64 не найдена: положите её в папку aida рядом с Material HUD или укажите путь";
  if (s.startsWith("AIDA64 not found: ")) return "AIDA64 не найдена: " + s.slice(18);
  if (s.startsWith("AIDA64 failed to start")) return s.replace("AIDA64 failed to start (code", "Не удалось запустить AIDA64 (код");
  if (s.startsWith("ETW unavailable")) return "ETW недоступен. Запустите от администратора, чтобы считать FPS.";
  return s;
}
