import { expect, test } from "bun:test";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import english from "../src/i18n/en.json";
import { TOURS } from "../src/lib/tours";

const source = join(import.meta.dir, "..", "src");
const files = readdirSync(source, { recursive: true, encoding: "utf8" }).filter((file) => file.endsWith(".svelte"));
const pages = files.map((file) => readFileSync(join(source, file), "utf8")).join("\n");

test("every step points at something that exists and has a text", () => {
  for (const [page, tour] of Object.entries(TOURS)) {
    expect(tour!.steps.length).toBeLessThanOrEqual(3);
    for (const { at, text } of tour!.steps) {
      expect(at.startsWith(`${page}.`)).toBe(true);
      expect(pages).toContain(`"${at}"`);
      expect(english[text]).toBeTruthy();
    }
  }
});
