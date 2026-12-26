// Runs before the installers are made: builds the interface and the parts that live outside the
// program, and leaves those in target/bundle, where packaging/<system>.json picks them up.
import { $ } from "bun";
import { cpSync, mkdirSync, rmSync } from "node:fs";
import { join } from "node:path";

const root = join(import.meta.dir, "..");
const target = process.env.CARGO_TARGET_DIR ?? join(root, "target");
const bundle = join(root, "target", "bundle");

$.cwd(root);
rmSync(bundle, { recursive: true, force: true });
mkdirSync(bundle, { recursive: true });

await $`bun run build`.cwd(join(root, "ui"));

if (process.platform === "win32") {
  await $`cargo build --release -p yapdeck-apo`;
  cpSync(join(target, "release", "yapdeck_apo.dll"), join(bundle, "yapdeck_apo.dll"));
}
if (process.platform === "darwin") {
  await $`sh packaging/macos/driver.sh`;
  cpSync(join(root, "target", "macos", "YapdeckMic.driver"), join(bundle, "YapdeckMic.driver"), { recursive: true });
}
