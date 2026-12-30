import type { ReactNode } from "react";
import { useBack } from "../hooks/useBack";

/** A panel that slides up from the bottom, over whatever it's about. */
export function Sheet({ label, onClose, children }: { label: string; onClose(): void; children: ReactNode }) {
  useBack(true, onClose);
  return (
    <div className="sheet-area" onClick={onClose}>
      <section className="sheet" role="dialog" aria-label={label} onClick={(e) => e.stopPropagation()}>
        {children}
      </section>
    </div>
  );
}
