import type { ReactNode } from "react";
import { useBack } from "../hooks/useBack";
import { Back } from "../icons";

/** A full screen that slides over the others. */
export function Page({ title, onClose, children }: { title: string; onClose(): void; children: ReactNode }) {
  useBack(true, onClose);
  return (
    <section className="screen page" role="dialog" aria-label={title}>
      <header>
        <button className="round plain" aria-label="Back" onClick={onClose}><Back /></button>
        <h1>{title}</h1>
      </header>
      <div className="scroll">{children}</div>
    </section>
  );
}
