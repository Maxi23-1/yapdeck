import { language, t } from "./i18n.svelte";
import { app } from "./state.svelte";

export interface Reach {
  text: string;
  live?: boolean;
  /** Nothing gets through before somebody sets it up. */
  fix?: boolean;
  muted?: boolean;
  sharing?: boolean;
  /** A program listens to another microphone. */
  skipped?: boolean;
}

/** Whether others can hear Yapdeck, and what is in the way. */
export function reach(): Reach {
  const { route } = app.settings;
  if (app.mixer.micMuted) return { text: t("mic.muted"), muted: true };
  if (!app.looked) return { text: "" };
  if (route === "off") return { text: t("mic.off"), fix: true };
  if (route === "direct" && !app.mic.attached) return { text: t("mic.notConnected"), fix: true };
  if (route === "direct" && app.mic.outdated) return { text: t("mic.outdated"), fix: true };
  if (route === "virtual" && app.platform !== "linux" && !app.devices.outputs.some((device) => device.isVirtual)) return { text: t("mic.noCable"), fix: true };
  if (app.mixer.sharing.length) return { text: t("mic.sharing", { names: new Intl.ListFormat(language()).format(app.mixer.sharing) }), sharing: true };
  if (app.bypass) {
    const { program: name, microphone } = app.bypass;
    return { text: microphone ? t("mic.elsewhere", { name, mic: microphone.name }) : t("mic.skipped", { name }), skipped: true };
  }
  return app.mic.live ? { text: t("mic.live"), live: true } : { text: t("mic.waiting") };
}
