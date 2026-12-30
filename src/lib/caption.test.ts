import { describe, expect, it } from "vitest";
import { clampTop, graphemes, groupLines, topWhileTyping } from "./caption";

const at = (top: number, text: string) => graphemes(text).map((g) => ({ text: g, top }));

describe("groupLines", () => {
  it("follows the page's own line breaks", () => {
    expect(groupLines([...at(0, "hello "), ...at(26, "world")])).toEqual(["hello", "world"]);
  });

  it("keeps emoji on the line they were typed on", () => {
    expect(groupLines([...at(0, "beach "), ...at(-2, "🏖️"), ...at(0, "!")])).toEqual(["beach 🏖️!"]);
  });

  it("is empty for an empty caption", () => {
    expect(groupLines([])).toEqual([]);
  });
});

it("treats joined emoji and accents as one character", () => {
  expect(graphemes("👩‍👩‍👧é")).toEqual(["👩‍👩‍👧", "é"]);
});

describe("caption position", () => {
  const area = { top: 40, bottom: 700 };

  it("can't be dragged off the screen", () => {
    expect(clampTop(-100, 42, area)).toBe(40);
    expect(clampTop(900, 42, area)).toBe(658);
    expect(clampTop(300, 42, area)).toBe(300);
  });

  it("only moves for the keyboard when it would be covered", () => {
    expect(topWhileTyping(600, 42, 800, 300)).toBe(458);
    expect(topWhileTyping(200, 42, 800, 300)).toBe(200);
    expect(topWhileTyping(600, 42, 800, 0)).toBe(600);
  });
});
