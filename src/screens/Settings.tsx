import { useEffect, useState } from "react";
import { device, explain, type AccountState } from "../lib/device";
import { settings, TIMES } from "../lib/settings";
import { Page } from "./Page";
import { Recovery } from "./Recovery";
import { Sheet } from "./Sheet";

const RECOVERY = {
  unknown: "Checking…",
  missing: "Not set up. Losing this phone would lose your account’s keys.",
  locked: "Set up in another app. Enter that key to finish here.",
  ready: "You can get back in with your recovery key.",
};

export function Settings({ account, onClose }: { account: AccountState; onClose(): void }) {
  const [seconds, setSeconds] = useState(settings.get().seconds);
  const [about, setAbout] = useState("");
  const [recovering, setRecovering] = useState(false);
  const [leaving, setLeaving] = useState(false);
  useEffect(() => void device.about().then(({ name, version }) => setAbout(`${name} ${version}`)), []);

  if (recovering) return <Recovery account={account} fromSettings onDone={() => setRecovering(false)} />;
  const { recovery } = account;
  return (
    <Page title="Settings" onClose={onClose}>
      <h2>Account</h2>
      <div className="card">
        <p>
          {account.id}
          <small>{account.connection === "online" ? "Connected" : account.connection === "offline" ? "Offline" : "Connecting…"}</small>
        </p>
        <button className="small" onClick={() => void device.share(account.id)}>Share</button>
      </div>
      <div className="card">
        <p>
          Recovery
          <small>{RECOVERY[recovery]}</small>
        </p>
        {(recovery === "missing" || recovery === "locked") && (
          <button className="small" onClick={() => setRecovering(true)}>{recovery === "missing" ? "Set up" : "Enter key"}</button>
        )}
      </div>

      <h2>New photos can be seen for</h2>
      <div className="choices" role="radiogroup" aria-label="New photos can be seen for">
        {TIMES.map((time) => (
          <button
            key={time}
            role="radio"
            aria-checked={seconds === time}
            onClick={() => {
              settings.set({ seconds: time });
              setSeconds(time);
            }}
          >
            {time} seconds
          </button>
        ))}
      </div>

      <button className="secondary danger" onClick={() => setLeaving(true)}>Sign out</button>
      <p className="muted centered">{about}</p>
      {leaving && <SignOut account={account} onClose={() => setLeaving(false)} />}
    </Page>
  );
}

function SignOut({ account, onClose }: { account: AccountState; onClose(): void }) {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const unsent = account.friends.some((f) => f.activity?.kind === "sending" || f.activity?.kind === "failed");
  return (
    <Sheet label="Sign out" onClose={onClose}>
      <h2>Sign out?</h2>
      <p className="muted">
        Unopened photos{unsent ? " and ones that haven’t been sent" : ""} will be gone from this phone.
        {account.recovery !== "ready" && " Your account has no recovery key on this phone yet, so set that up first if you plan to come back."}
      </p>
      {problem && <p className="problem" role="alert">{problem}</p>}
      <button
        className="secondary danger"
        disabled={busy}
        onClick={async () => {
          setBusy(true);
          await device.account.signOut().catch((error) => setProblem(explain(error)));
          setBusy(false);
        }}
      >
        {busy ? "Signing out…" : "Sign out"}
      </button>
      <button className="quiet" onClick={onClose}>Stay</button>
    </Sheet>
  );
}
