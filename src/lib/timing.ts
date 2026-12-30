/** Measurements for tuning on a real phone. Compiled in only when VITE_TIMING is set. */
export const TIMING = import.meta.env.VITE_TIMING === "1";

export type Mark = "start" | "shutter" | "freeze" | "send" | "open";
export const TARGETS: Record<Mark, { label: string; ms: number }> = {
  start: { label: "App start to live camera", ms: 1000 },
  shutter: { label: "Tap to frozen photo", ms: 34 },
  freeze: { label: "of that, native freeze", ms: 17 },
  send: { label: "Send to back at camera", ms: 34 },
  open: { label: "Tap to open snap", ms: 34 },
};

type Listener = () => void;
const latest = new Map<Mark, number>();
const listeners = new Set<Listener>();
let worst = 0;

export const timing = {
  record(mark: Mark, ms: number) {
    if (!TIMING) return;
    latest.set(mark, Math.round(ms));
    listeners.forEach((l) => l());
  },
  /** Runs once the next frame is actually on screen, not merely requested. */
  afterPaint(done: () => void) {
    if (TIMING) requestAnimationFrame(() => setTimeout(done));
  },
  latest: (mark: Mark) => latest.get(mark),
  takeWorstFrame() {
    const value = worst;
    worst = 0;
    return Math.round(value);
  },
  subscribe(listener: Listener) {
    listeners.add(listener);
    return () => void listeners.delete(listener);
  },
};

if (TIMING) {
  let last = performance.now();
  const tick = (now: number) => {
    // Long gaps are the app being in the background, not slowness.
    if (now - last < 1000) worst = Math.max(worst, now - last);
    last = now;
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
}
