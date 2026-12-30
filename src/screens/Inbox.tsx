import type { Ref } from "react";
import { useBack } from "../hooks/useBack";
import { Back } from "../icons";
import type { SnapSummary } from "../lib/device";

export function Inbox({ ref, open, snaps, onOpen, onClose }: {
  ref: Ref<HTMLElement>;
  open: boolean;
  snaps: SnapSummary[];
  onOpen(snap: SnapSummary, tappedAt: number): void;
  onClose(): void;
}) {
  useBack(open, onClose);
  return (
    <section ref={ref} className="screen inbox" aria-label="Inbox" inert={!open}>
      <header>
        <h1>Inbox</h1>
        <button className="round plain" aria-label="Back to camera" onClick={onClose}><Back /></button>
      </header>
      {snaps.length ? (
        <ul>
          {snaps.map((snap) => (
            <li key={snap.id}>
              <button className="row" onClick={(e) => onOpen(snap, e.timeStamp)}>
                <span className="face" aria-hidden="true">{snap.from[0]}</span>
                <span className="grow">
                  {snap.from}
                  <small>Tap to view once</small>
                </span>
                <span className="unread" aria-hidden="true" />
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <p className="empty">Nothing waiting. New photos show up here.</p>
      )}
    </section>
  );
}
