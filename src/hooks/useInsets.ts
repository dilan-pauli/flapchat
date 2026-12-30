import { useEffect, useState } from "react";
import { device, type Insets } from "../lib/device";

/** Publishes the system bars and keyboard to CSS and returns the keyboard height, in CSS pixels. */
export function useKeyboard(): number {
  const [keyboard, setKeyboard] = useState(0);
  useEffect(() => {
    const apply = (insets: Insets) => {
      const { style } = document.documentElement;
      style.setProperty("--safe-top", `${insets.top}px`);
      style.setProperty("--safe-bottom", `${insets.bottom}px`);
      style.setProperty("--keyboard", `${insets.keyboard}px`);
      setKeyboard(insets.keyboard);
    };
    void device.insets.current().then(apply);
    return device.insets.onChange(apply);
  }, []);
  return keyboard;
}
