import { useEffect, useRef, type RefObject } from "react";

const SLOP = 10;
/** Pixels per millisecond that counts as a flick. */
const FLICK = 0.4;

/**
 * Slides a panel in from the left, following the finger. Moves happen directly on the element:
 * going through React on every touch event is how swipes start to feel sticky.
 */
export function useSwipe(
  surface: RefObject<HTMLElement | null>,
  panel: RefObject<HTMLElement | null>,
  open: boolean,
  enabled: boolean,
  onChange: (open: boolean) => void,
) {
  const change = useRef(onChange);
  change.current = onChange;

  useEffect(() => {
    if (panel.current) panel.current.style.transform = open ? "translate3d(0,0,0)" : "translate3d(-100%,0,0)";
  }, [open, panel]);

  useEffect(() => {
    const area = surface.current;
    if (!area || !enabled) return;
    let start: { x: number; y: number; at: number; id: number } | null = null;
    let sliding = false;

    const down = (e: PointerEvent) => {
      if (e.isPrimary) start = { x: e.clientX, y: e.clientY, at: e.timeStamp, id: e.pointerId };
      sliding = false;
    };
    const move = (e: PointerEvent) => {
      if (!start || e.pointerId !== start.id || !panel.current) return;
      const dx = e.clientX - start.x;
      if (!sliding) {
        const dy = Math.abs(e.clientY - start.y);
        if (Math.abs(dx) < SLOP && dy < SLOP) return;
        if (dy > Math.abs(dx) || (open ? dx > 0 : dx < 0)) {
          start = null;
          return;
        }
        sliding = true;
        area.setPointerCapture(e.pointerId);
        panel.current.style.transition = "none";
      }
      const offset = Math.min(0, Math.max(-innerWidth, (open ? 0 : -innerWidth) + dx));
      panel.current.style.transform = `translate3d(${offset}px,0,0)`;
    };
    const up = (e: PointerEvent) => {
      if (!start || !sliding || !panel.current) {
        start = null;
        return;
      }
      const dx = e.clientX - start.x;
      const speed = dx / Math.max(1, e.timeStamp - start.at);
      const next = Math.abs(speed) > FLICK ? speed > 0 : open ? dx > -innerWidth / 3 : dx > innerWidth / 3;
      start = null;
      panel.current.style.transition = "";
      panel.current.style.transform = next ? "translate3d(0,0,0)" : "translate3d(-100%,0,0)";
      if (next !== open && e.type !== "pointercancel") change.current(next);
    };
    /** The tap that ends a swipe must not also press what is under the finger. */
    const click = (e: MouseEvent) => {
      if (sliding) e.stopPropagation();
      sliding = false;
    };
    area.addEventListener("pointerdown", down);
    area.addEventListener("pointermove", move);
    area.addEventListener("pointerup", up);
    area.addEventListener("pointercancel", up);
    area.addEventListener("click", click, true);
    return () => {
      area.removeEventListener("pointerdown", down);
      area.removeEventListener("pointermove", move);
      area.removeEventListener("pointerup", up);
      area.removeEventListener("pointercancel", up);
      area.removeEventListener("click", click, true);
    };
  }, [open, enabled, surface, panel]);
}
