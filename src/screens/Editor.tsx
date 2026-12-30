import { useRef, useState } from "react";
import { useBack } from "../hooks/useBack";
import { Close, Send } from "../icons";
import type { RenderedCaption } from "../lib/caption";
import { settings, TIMES } from "../lib/settings";
import { Caption, type CaptionHandle } from "./Caption";

export interface Draft {
  caption: RenderedCaption | null;
  seconds: number;
}

export function Editor({ keyboard, onDiscard, onNext }: { keyboard: number; onDiscard(): void; onNext(draft: Draft): void }) {
  const caption = useRef<CaptionHandle>(null);
  const [typing, setTyping] = useState(false);
  const [seconds, setSeconds] = useState(settings.get().seconds);
  useBack(true, () => (typing ? caption.current?.finish() : onDiscard()));

  return (
    <section
      className="screen editor"
      aria-label="Edit photo"
      onClick={(e) => (typing ? caption.current?.finish() : caption.current?.type(e.clientY))}
    >
      <Caption ref={caption} keyboard={keyboard} onTyping={setTyping} />
      <div className="top-bar" data-quiet={typing} onClick={(e) => e.stopPropagation()}>
        <button className="round" aria-label="Discard photo" onClick={onDiscard}><Close /></button>
        <button
          className="round time"
          aria-label={`Visible for ${seconds} seconds. Change`}
          onClick={() => setSeconds(TIMES[(TIMES.indexOf(seconds) + 1) % TIMES.length]!)}
        >
          {seconds}s
        </button>
      </div>
      <div className="bottom-bar end" data-quiet={typing} onClick={(e) => e.stopPropagation()}>
        <button className="primary" onClick={() => onNext({ caption: caption.current?.render() ?? null, seconds })}>
          Send to <Send />
        </button>
      </div>
    </section>
  );
}
