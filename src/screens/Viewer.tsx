import { useEffect, useRef } from "react";
import { useBack } from "../hooks/useBack";

/** Shows an already decoded photo, so opening it is only a matter of putting it on screen. */
export function Viewer({ photo, from, seconds, onDone }: { photo: HTMLImageElement; from: string; seconds: number; onDone(): void }) {
  const holder = useRef<HTMLDivElement>(null);
  const done = useRef(onDone);
  done.current = onDone;
  useBack(true, onDone);

  useEffect(() => {
    photo.alt = `Photo from ${from}`;
    holder.current!.prepend(photo);
    const timer = setTimeout(() => done.current(), seconds * 1000);
    return () => {
      clearTimeout(timer);
      photo.remove();
    };
  }, [photo, from, seconds]);

  return (
    <div ref={holder} className="screen viewer" role="dialog" aria-label={`Photo from ${from}. Tap to close`} onClick={onDone}>
      <svg className="ring" viewBox="0 0 36 36" aria-hidden="true">
        <circle cx="18" cy="18" r="15" />
        <circle cx="18" cy="18" r="15" pathLength="1" style={{ animationDuration: `${seconds}s` }} />
      </svg>
    </div>
  );
}
