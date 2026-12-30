import { useEffect, useRef } from "react";
import { useBack } from "../hooks/useBack";

/** Shows an already decoded photo, so opening it is only a matter of putting it on screen. */
export function Viewer({ image, from, seconds, onTap, onDone }: {
  image: HTMLImageElement;
  from: string;
  seconds: number;
  onTap(): void;
  onDone(): void;
}) {
  const holder = useRef<HTMLDivElement>(null);
  const done = useRef(onDone);
  done.current = onDone;
  useBack(true, onDone);

  useEffect(() => {
    image.alt = `Photo from ${from}`;
    holder.current!.prepend(image);
    const timer = setTimeout(() => done.current(), seconds * 1000);
    // Leaving the app ends it too, so it can't be left open for someone else to find.
    const left = () => document.hidden && done.current();
    document.addEventListener("visibilitychange", left);
    return () => {
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", left);
      image.remove();
    };
  }, [image, from, seconds]);

  return (
    <div ref={holder} className="screen viewer" role="dialog" aria-label={`Photo from ${from}. Tap to close`} onClick={onTap}>
      <svg className="ring" viewBox="0 0 36 36" aria-hidden="true">
        <circle cx="18" cy="18" r="15" />
        <circle cx="18" cy="18" r="15" pathLength="1" style={{ animationDuration: `${seconds}s` }} />
      </svg>
    </div>
  );
}
