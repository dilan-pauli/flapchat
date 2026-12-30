import { useEffect, useImperativeHandle, useLayoutEffect, useRef, useState, type PointerEvent, type Ref } from "react";
import { BAR_COLOR, CAPTION, MAX_LENGTH, clampTop, readLines, renderCaption, topWhileTyping, type RenderedCaption } from "../lib/caption";

const DRAG_SLOP = 8;
/** Room left for the buttons above and below the photo. */
const MARGIN = { top: 72, bottom: 104 };

export interface CaptionHandle {
  /** Begins typing, with a new caption appearing where the photo was touched. */
  type(atY: number): void;
  finish(): void;
  readonly typing: boolean;
  render(): RenderedCaption | null;
}

const tidy = (text: string) => text.replace(/\n{2,}/g, "\n").replace(/^\n/, "");

export function Caption({ ref, keyboard, onTyping }: { ref: Ref<CaptionHandle>; keyboard: number; onTyping(typing: boolean): void }) {
  const [text, setText] = useState("");
  const [typing, setTyping] = useState(false);
  const bar = useRef<HTMLDivElement>(null);
  const shown = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  const top = useRef(innerHeight * 0.6);
  const drag = useRef<{ from: number; top: number; moved: boolean } | null>(null);

  const place = (y: number) => {
    if (bar.current) bar.current.style.transform = `translate3d(0,${y}px,0)`;
  };
  const clamp = (y: number) =>
    clampTop(y, bar.current?.offsetHeight ?? 0, { top: MARGIN.top, bottom: innerHeight - MARGIN.bottom });

  useLayoutEffect(() => {
    const height = bar.current?.offsetHeight ?? 0;
    place(typing ? topWhileTyping(top.current, height, innerHeight, keyboard) : clamp(top.current));
  }, [typing, keyboard, text]);

  useEffect(() => onTyping(typing), [typing, onTyping]);

  // Android can hide the keyboard without taking focus away, which would leave us stuck typing.
  const hadKeyboard = useRef(false);
  useEffect(() => {
    if (keyboard > 0) hadKeyboard.current = true;
    else if (hadKeyboard.current) {
      hadKeyboard.current = false;
      input.current?.blur();
    }
  }, [keyboard]);

  useImperativeHandle(ref, () => ({
    type(atY) {
      if (!text) top.current = clamp(atY - CAPTION.lineHeight);
      // Must happen inside the tap itself, or the keyboard won't open.
      input.current?.focus({ preventScroll: true });
    },
    finish: () => input.current?.blur(),
    get typing() {
      return typing;
    },
    render() {
      if (!text.trim() || !shown.current) return null;
      return renderCaption(readLines(shown.current), { width: innerWidth, height: innerHeight }, clamp(top.current));
    },
  }));

  const down = (e: PointerEvent) => {
    if (typing) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { from: e.clientY, top: clamp(top.current), moved: false };
  };
  const move = (e: PointerEvent) => {
    const d = drag.current;
    if (!d) return;
    const dy = e.clientY - d.from;
    if (!d.moved && Math.abs(dy) < DRAG_SLOP) return;
    d.moved = true;
    bar.current!.classList.add("dragging");
    top.current = clamp(d.top + dy);
    place(top.current);
  };
  const up = () => {
    bar.current?.classList.remove("dragging");
    if (drag.current && !drag.current.moved) input.current?.focus({ preventScroll: true });
    drag.current = null;
  };

  const { fontSize, lineHeight, paddingX, paddingY, fontFamily, fontWeight } = CAPTION;
  return (
    <div
      ref={bar}
      className="caption"
      data-visible={typing || !!text}
      style={{ background: BAR_COLOR, font: `${fontWeight} ${fontSize}px/${lineHeight}px ${fontFamily}`, padding: `${paddingY}px ${paddingX}px` }}
      onClick={(e) => e.stopPropagation()}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={up}
    >
      {/* What you see is this text. The box you type in lies invisibly on top of it. */}
      <div ref={shown} className="caption-text">{text}</div>
      {(!text || text.endsWith("\n")) && <div className="caption-text">&#8203;</div>}
      <textarea
        ref={input}
        aria-label="Caption"
        value={text}
        maxLength={MAX_LENGTH}
        rows={1}
        tabIndex={typing ? 0 : -1}
        style={{ padding: `${paddingY}px ${paddingX}px`, pointerEvents: typing ? "auto" : "none" }}
        onChange={(e) => setText(tidy(e.target.value))}
        onFocus={() => setTyping(true)}
        onBlur={() => {
          setText((t) => t.trim());
          setTyping(false);
        }}
      />
    </div>
  );
}
