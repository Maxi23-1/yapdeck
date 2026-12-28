import { call } from "./bridge";
import { t } from "./i18n.svelte";
import { app, attempt, toast } from "./state.svelte";

/** Files, folders and sound lists the user picked or dropped. One file opens the editor. */
export async function openPaths(paths: string[]) {
  const voice = paths.find((path) => path.toLowerCase().endsWith(".yapvoice"));
  if (voice) {
    const added = await attempt(call("import_voice", { path: voice }));
    if (added && !app.settings.onboarded) toast(t("lab.saved", { name: added.name }));
    else if (added) app.page = "voices";
    return;
  }
  const pack = paths.find((path) => path.toLowerCase().endsWith(".yappack"));
  if (pack) {
    const found = await attempt(call("read_pack", { path: pack }));
    if (found) app.sheet = { type: "pack", path: pack, pack: found };
    return;
  }
  const files = await attempt(call("scan_paths", { paths }));
  if (!files) return;
  if (!files.length) return toast(t("add.nothingFound"), { tone: "bad" });
  if (files.length === 1 && paths.length === 1) {
    const draft = await attempt(call("draft_from_file", { path: files[0].path }));
    if (draft) app.sheet = { type: "draft", draft };
    return;
  }
  app.sheet = { type: "files", files, title: t("add.files") };
}
