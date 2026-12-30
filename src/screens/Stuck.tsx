import { useState } from "react";
import { device } from "../lib/device";

/** There is an account on this phone, but it wouldn't open. */
export function Stuck({ problem }: { problem: string | null }) {
  const [sure, setSure] = useState(false);
  return (
    <section className="screen ask" aria-label="Couldn’t open your account">
      <h1>Couldn’t open your account</h1>
      <p className="muted">{problem} Restarting your phone may help too.</p>
      <button className="primary wide" onClick={() => void device.state.restore()}>Try again</button>
      <button className="quiet" onClick={() => (sure ? void device.account.signOut() : setSure(true))}>
        {sure ? "Tap again to erase it from this phone" : "Start over"}
      </button>
    </section>
  );
}
