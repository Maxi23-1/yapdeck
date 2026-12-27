// Publishes the draft that the release workflow left behind:
//   bun packaging/publish.ts v0.1.1 notes.md "What changed, in a line or two."
// Needs the GitHub CLI. The last argument is what the app shows next to "Update now".

import { mkdtemp, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { $ } from "bun";

const [tag, notes, summary] = process.argv.slice(2);
if (!tag || !notes || !summary) throw new Error('usage: publish.ts <tag> <notes.md> "<summary>"');

const release = await $`gh release view ${tag} --json isDraft,assets,url`.json();
if (!release.isDraft) throw new Error(`${tag} is already public`);
const repository = (await $`gh repo view --json nameWithOwner --jq .nameWithOwner`.text()).trim();
const names = new Set<string>(release.assets.map((asset: { name: string }) => asset.name));

const folder = await mkdtemp(join(tmpdir(), "yapdeck-release-"));
await $`gh release download ${tag} --pattern latest.json --dir ${folder}`;
const file = join(folder, "latest.json");
const latest = await Bun.file(file).json();
if (`v${latest.version}` !== tag) throw new Error(`latest.json is for ${latest.version}`);

// While it is a draft, the addresses lead to GitHub's API, which answers few requests an hour.
const assets = await $`gh api repos/${repository}/releases --jq ${`.[] | select(.tag_name == "${tag}") | .assets[] | [.id, .name] | @tsv`}`.text();
const byId = new Map(assets.trim().split("\n").map((line) => line.split("\t") as [string, string]));
for (const [platform, build] of Object.entries<{ url: string }>(latest.platforms)) {
  const last = build.url.split("/").at(-1)!;
  const name = byId.get(last) ?? last;
  if (!names.has(name)) throw new Error(`${platform}: no file for ${build.url}`);
  build.url = `https://github.com/${repository}/releases/download/${tag}/${name}`;
}
for (const platform of ["windows-x86_64", "darwin-aarch64", "darwin-x86_64", "linux-x86_64"]) {
  if (!latest.platforms[platform]) throw new Error(`nothing for ${platform}`);
}
// The app cannot do without these, but people download them by hand and nothing else would notice.
for (const file of [`Yapdeck_${latest.version}_x64-setup.exe`, `Yapdeck_${latest.version}_x64-portable.zip`]) {
  if (!names.has(file)) throw new Error(`${file} is missing`);
}
latest.notes = summary;
await writeFile(file, JSON.stringify(latest, null, 2));

await $`gh release upload ${tag} ${file} --clobber`;
await $`gh release edit ${tag} --title ${`Yapdeck ${latest.version}`} --notes-file ${notes} --draft=false --latest`;
