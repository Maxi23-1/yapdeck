import { expect, test } from "bun:test";
import { marks, stamp } from "../src/components/ruler";

const names = (from: number, to: number, width = 840) => marks(from, to, width).filter((mark) => mark.name).map((mark) => mark.name);

test("the ruler has as many names as fit, however far it is zoomed in", () => {
  expect(names(0, 8)).toEqual(["0:00", "0:01", "0:02", "0:03", "0:04", "0:05", "0:06", "0:07", "0:08"]);
  expect(names(59.95, 60.35)).toEqual(["0:59.95", "1:00.00", "1:00.05", "1:00.10", "1:00.15", "1:00.20", "1:00.25", "1:00.30", "1:00.35"]);
  for (const long of [0.3, 2, 47, 200, 3600, 40_000]) {
    const all = marks(1, 1 + long, 840);
    const named = all.filter((mark) => mark.name);
    expect(named.length).toBeLessThanOrEqual(11);
    expect(all.every((mark) => mark.at >= 1 - 1e-9 && mark.at <= 1 + long)).toBe(true);
  }
  expect(marks(0, 0, 840)).toEqual([]);
});

test("moments are written as finely as the length of the sound asks for", () => {
  const clock = (seconds: number) => `0:0${seconds}`;
  expect(stamp(3.27, 90, clock, String)).toBe("0:03.2");
  expect(stamp(3.27, 8, clock, String)).toBe("3.27");
});
