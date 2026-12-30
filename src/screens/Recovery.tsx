import { useEffect, useState } from "react";
import { useBack } from "../hooks/useBack";
import { device, explain, type AccountState } from "../lib/device";

/** Makes a recovery key, or takes the one made earlier. Skips itself when there's nothing to do. */
export function Recovery({ account, fromSettings, onDone }: { account: AccountState; fromSettings?: boolean; onDone(): void }) {
  const { recovery } = account;
  const [key, setKey] = useState<string | null>(null);
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  // A new key is only ever shown here, so going back mustn't lose it.
  useBack(!!fromSettings, () => !key && !busy && onDone());

  // Creating one also makes the account ready, but then the key still has to be saved.
  const nothingToDo = recovery === "ready" && !key && !busy;
  useEffect(() => {
    if (nothingToDo) onDone();
  }, [nothingToDo]);

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    setProblem(null);
    await action().catch((error) => setProblem(explain(error)));
    setBusy(false);
  };
  const later = <button className="quiet" disabled={busy} onClick={onDone}>{fromSettings ? "Cancel" : "Later"}</button>;

  if (key) {
    return (
      <section className="screen ask" aria-label="Your recovery key">
        <h1>Save this key</h1>
        <p className="muted">
          It’s the only way back into your account if you lose this phone. Nobody can look it up for you, so keep it in a password manager or
          write it down.
        </p>
        <p className="key" aria-label="Recovery key">{key}</p>
        <div className="pair">
          <button className="secondary" onClick={() => void device.copy(key).then(() => setCopied(true))}>{copied ? "Copied" : "Copy"}</button>
          <button className="secondary" onClick={() => void device.share(key)}>Share</button>
        </div>
        <button className="primary wide" onClick={onDone}>I’ve saved it</button>
      </section>
    );
  }
  if (nothingToDo) return null;
  if (recovery === "unknown") {
    return (
      <section className="screen ask" aria-label="Checking your account">
        <h1>Signed in</h1>
        <p className="muted" role="status">Checking your account…</p>
        {later}
      </section>
    );
  }
  if (recovery === "locked") {
    return (
      <form
        className="screen ask"
        aria-label="Enter your recovery key"
        onSubmit={(e) => {
          e.preventDefault();
          void run(() => device.account.useRecoveryKey(typed));
        }}
      >
        <h1>Enter your recovery key</h1>
        <p className="muted">You made one when you set up this account in another app. It proves to your friends that this phone is yours.</p>
        <input
          className="field"
          value={typed}
          onChange={(e) => setTyped(e.target.value)}
          placeholder="Recovery key"
          aria-label="Recovery key"
          autoCapitalize="none"
          autoCorrect="off"
          autoComplete="off"
          spellCheck={false}
        />
        {problem && <p className="problem" role="alert">{problem}</p>}
        <button className="primary wide" disabled={!typed.trim() || busy}>{busy ? "Checking…" : "Continue"}</button>
        {later}
      </form>
    );
  }
  return (
    <section className="screen ask" aria-label="Keep your account safe">
      <h1>Keep your account safe</h1>
      <p className="muted">Your photos are locked with keys that only this phone has. A recovery key gets you back in if you lose it or change phones.</p>
      {problem && <p className="problem" role="alert">{problem}</p>}
      <button className="primary wide" disabled={busy} onClick={() => run(async () => setKey(await device.account.createRecoveryKey()))}>
        {busy ? "Making your key…" : "Make a recovery key"}
      </button>
      {later}
    </section>
  );
}
