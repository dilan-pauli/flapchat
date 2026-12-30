import { useEffect, useRef } from "react";
import { device } from "../lib/device";

const handlers: (() => void)[] = [];
let watching = false;

function watch() {
  if (watching) return;
  watching = true;
  if (!device.native) {
    addEventListener("keydown", (e) => e.key === "Escape" && handlers.at(-1)?.());
    return;
  }
  void import("@tauri-apps/api/app").then(({ onBackButtonPress }) =>
    onBackButtonPress(() => {
      const handler = handlers.at(-1);
      if (handler) handler();
      else void device.leave();
    }),
  );
}

/** While `active`, the back gesture runs `handler`. The most recent screen wins. */
export function useBack(active: boolean, handler: () => void) {
  const latest = useRef(handler);
  latest.current = handler;
  useEffect(() => {
    watch();
    if (!active) return;
    const run = () => latest.current();
    handlers.push(run);
    return () => void handlers.splice(handlers.indexOf(run), 1);
  }, [active]);
}
