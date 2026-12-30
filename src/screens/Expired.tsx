import { useState } from "react";
import { device } from "../lib/device";

/** The server ended the session, for example because someone signed this phone out remotely. */
export function Expired() {
  const [busy, setBusy] = useState(false);
  return (
    <section className="screen ask" role="alertdialog" aria-label="Signed out">
      <h1>You’ve been signed out</h1>
      <p className="muted">Your server ended this phone’s session. Photos you hadn’t opened yet can’t be recovered.</p>
      <button
        className="primary wide"
        disabled={busy}
        onClick={() => {
          setBusy(true);
          void device.account.signOut().finally(() => setBusy(false));
        }}
      >
        Sign in again
      </button>
    </section>
  );
}
