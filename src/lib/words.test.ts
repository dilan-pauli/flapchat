import { expect, test } from "vitest";
import type { Friend } from "./device";
import { ago, initial, status } from "./words";

const NOW = 1_000_000_000_000;
const friend = (more: Partial<Friend>): Friend => ({ id: "@a:b", name: "A", accepted: true, waiting: [], activity: null, ...more });
const photo = (ready: boolean) => ({ id: "$1", seconds: 5, at: NOW, ready });

test("times are rounded down, and a clock that's a little off never goes negative", () => {
  expect(ago(NOW + 5000, NOW)).toBe("just now");
  expect(ago(NOW - 59 * 60_000, NOW)).toBe("59 min ago");
  expect(ago(NOW - 61 * 60_000, NOW)).toBe("1 h ago");
  expect(ago(NOW - 49 * 3_600_000, NOW)).toBe("2 d ago");
});

test("names of any kind get an initial", () => {
  expect(initial("robin")).toBe("R");
  expect(initial("👩‍🚀 Sally")).toBe("👩‍🚀");
  expect(initial("  ")).toBe("?");
});

test("an unopened photo matters more than anything sent", () => {
  const activity = { kind: "failed" as const, at: NOW, reason: "x" };
  expect(status(friend({ waiting: [photo(true)], activity }), "online")).toBe("New photo");
  expect(status(friend({ waiting: [photo(true), photo(false)] }), "online")).toBe("2 new photos");
  expect(status(friend({ waiting: [photo(false)] }), "offline")).toMatch(/online/);
  expect(status(friend({ activity }), "online")).toBe("Couldn’t send");
  expect(status(friend({ accepted: false }), "online")).toMatch(/accepted/);
});
