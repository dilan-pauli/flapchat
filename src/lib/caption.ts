/**
 * The caption is typed as ordinary page text, then redrawn into the photo. Both have to agree
 * exactly, so line breaks are read back from the page rather than worked out a second time.
 */

export interface CaptionStyle {
  /** CSS pixels. */
  fontSize: number;
  lineHeight: number;
  paddingX: number;
  paddingY: number;
  fontFamily: string;
  fontWeight: number;
}

export const CAPTION: CaptionStyle = {
  fontSize: 19,
  lineHeight: 26,
  paddingX: 18,
  paddingY: 8,
  fontFamily: "system-ui, Roboto, sans-serif",
  fontWeight: 500,
};

export const BAR_COLOR = "rgba(12, 9, 8, 0.58)";
export const MAX_LENGTH = 250;

export interface Glyph {
  text: string;
  top: number;
}

/** Groups characters into the lines the browser laid them out on. */
export function groupLines(glyphs: Glyph[]): string[] {
  const lines: { top: number; text: string }[] = [];
  for (const glyph of glyphs) {
    const line = lines.at(-1);
    // Emoji sit a pixel or two off the baseline of their neighbours, so allow some slack.
    if (line && Math.abs(line.top - glyph.top) < CAPTION.lineHeight / 2) line.text += glyph.text;
    else lines.push({ top: glyph.top, text: glyph.text });
  }
  return lines.map((line) => line.text.replace(/\s+$/, ""));
}

/** Splits by what people see as one character, so emoji and accents are never cut in half. */
export function graphemes(text: string): string[] {
  return Array.from(new Intl.Segmenter(undefined, { granularity: "grapheme" }).segment(text), (s) => s.segment);
}

export function readLines(element: HTMLElement): string[] {
  const node = element.firstChild;
  if (!(node instanceof Text)) return [];
  const range = document.createRange();
  const glyphs: Glyph[] = [];
  let offset = 0;
  for (const text of graphemes(node.data)) {
    range.setStart(node, offset);
    offset += text.length;
    range.setEnd(node, offset);
    // Break characters have no box of their own.
    const box = range.getClientRects()[0];
    if (box && !/^[\r\n]+$/.test(text)) glyphs.push({ text, top: box.top });
  }
  return groupLines(glyphs);
}

/** Keeps the bar fully on screen: below the status bar, above the buttons. */
export function clampTop(top: number, barHeight: number, area: { top: number; bottom: number }): number {
  return Math.max(area.top, Math.min(top, area.bottom - barHeight));
}

/** Where the bar sits while typing: where it was, unless the keyboard would hide it. */
export function topWhileTyping(top: number, barHeight: number, screenHeight: number, keyboard: number): number {
  if (keyboard <= 0) return top;
  return Math.min(top, screenHeight - keyboard - barHeight);
}

export interface RenderedCaption {
  /** PNG, as wide as the screen in device pixels. */
  png: string;
  /** Top edge as a fraction of the screen height. */
  top: number;
}

export function renderCaption(
  lines: string[],
  screen: { width: number; height: number },
  top: number,
  scale = window.devicePixelRatio,
): RenderedCaption {
  const { fontSize, lineHeight, paddingY, fontFamily, fontWeight } = CAPTION;
  const height = lines.length * lineHeight + paddingY * 2;
  const canvas = document.createElement("canvas");
  canvas.width = Math.round(screen.width * scale);
  canvas.height = Math.round(height * scale);
  const context = canvas.getContext("2d")!;
  context.scale(scale, scale);
  context.fillStyle = BAR_COLOR;
  context.fillRect(0, 0, screen.width, height);
  context.font = `${fontWeight} ${fontSize}px ${fontFamily}`;
  context.fillStyle = "#fff";
  context.textAlign = "center";
  context.textBaseline = "alphabetic";
  // Centre the font's own box in each line, in whole pixels and rounding up the page, because
  // that's how page layout does it. Half a pixel out is enough to see the text jump on opening.
  const metrics = context.measureText("x");
  const ascent = Math.round(metrics.fontBoundingBoxAscent);
  const descent = Math.round(metrics.fontBoundingBoxDescent);
  const baseline = Math.floor((lineHeight - ascent - descent) / 2) + ascent;
  lines.forEach((line, i) => context.fillText(line, screen.width / 2, paddingY + i * lineHeight + baseline));
  return { png: canvas.toDataURL("image/png").split(",")[1]!, top: top / screen.height };
}
