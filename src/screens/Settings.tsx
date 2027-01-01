import { useEffect, useState } from "react";
import { device, explain, type AccountState, type Notifications } from "../lib/device";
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

const NOTIFICATIONS: Record<Notifications, string> = {
  on: "On, for new photos and friend requests.",
  off: "Off. Photos wait until you open the app.",
  ask: "Off. Photos wait until you open the app.",
  blocked: "Switched off in your phone’s settings.",
  unavailable: "This phone has no push service. Install one, such as ntfy, then open this app again.",
};

export function Settings({ account, onClose }: { account: AccountState; onClose(): void }) {
  const [seconds, setSeconds] = useState(settings.get().seconds);
  const [about, setAbout] = useState("");
  const [recovering, setRecovering] = useState(false);
  const [leaving, setLeaving] = useState(false);
  const [notifications, setNotifications] = useState<Notifications | null>(null);
  useEffect(() => void device.about().then(({ name, version }) => setAbout(`${name} ${version}`)), []);
  useEffect(() => {
    // Again after coming back from the phone's own settings.
    const check = () => void (document.hidden || device.notifications.state().then(setNotifications));
    check();
    document.addEventListener("visibilitychange", check);
    return () => document.removeEventListener("visibilitychange", check);
  }, []);

  const changeNotifications = async () => {
    if (notifications === "blocked") return device.openAppSettings();
    setNotifications(await (notifications === "on" ? device.notifications.turnOff() : device.notifications.turnOn()));
  };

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

      <h2>Notifications</h2>
      <div className="card">
        <p>
          When the app is closed
          <small>
            {notifications === "on" && !account.reachable
              ? "Setting up. This needs a connection to your server and your phone’s push service."
              : notifications && NOTIFICATIONS[notifications]}
          </small>
        </p>
        {notifications && notifications !== "unavailable" && (
          <button className="small" onClick={() => void changeNotifications()}>
            {notifications === "on" ? "Turn off" : notifications === "blocked" ? "Open settings" : "Turn on"}
          </button>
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
