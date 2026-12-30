import { useEffect, useRef, useState } from "react";
import { useBack } from "../hooks/useBack";
import { device, explain, isFailure, type AppState, type BrowserSignIn, type ServerInfo } from "../lib/device";

const PAUSE_MS = 600;
/** Open to everyone, for people who don't have a server yet. */
const PUBLIC_SERVER = "matrix.org";

/** First launch: pick a server, and its own ways to sign in appear underneath. */
export function Welcome({ state }: { state: AppState }) {
  const [typed, setTyped] = useState("");
  const [server, setServer] = useState<ServerInfo | null>(null);
  const [looking, setLooking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [askClientId, setAskClientId] = useState(false);
  const [clientId, setClientId] = useState("");
  const latest = useRef(0);

  const look = async (address: string) => {
    const attempt = ++latest.current;
    setLooking(true);
    try {
      const found = await device.signIn.find(address);
      if (attempt === latest.current) setServer(found);
    } catch (error) {
      if (attempt === latest.current) setProblem(explain(error));
    }
    if (attempt === latest.current) setLooking(false);
  };

  useEffect(() => {
    latest.current++;
    setServer(null);
    setProblem(null);
    setLooking(false);
    setAskClientId(false);
    // Wait for something that could be a whole address.
    if (!/[^\s.]\.[^\s.]{2,}|localhost/.test(typed.trim())) return;
    const timer = setTimeout(() => void look(typed), PAUSE_MS);
    return () => clearTimeout(timer);
  }, [typed]);

  // Whatever went wrong in the browser arrives with the state.
  useEffect(() => setProblem(state.problem), [state.problem]);

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    setProblem(null);
    try {
      await action();
    } catch (error) {
      setProblem(explain(error));
      if (isFailure(error) && error.needsClientId) setAskClientId(true);
    }
    setBusy(false);
  };
  const browse = (how: BrowserSignIn) => run(() => device.signIn.browser(how));
  const oauth = (register: boolean) => browse({ kind: "oauth", register, clientId: clientId.trim() || undefined });

  if (state.inBrowser) return <InBrowser server={server?.name ?? "your server"} />;
  return (
    <section className="screen ask" aria-label="Welcome">
      <div className="scroll">
        <h1>Seen once,<br />then gone</h1>
        <p className="muted">Take a photo, write on it, send it to a friend. Once they’ve looked, it disappears.</p>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (typed.trim() && !server) void look(typed);
          }}
        >
          <label htmlFor="server">Your Matrix server</label>
          <input
            id="server"
            className="field"
            value={typed}
            onChange={(e) => setTyped(e.target.value)}
            placeholder="example.org"
            autoCapitalize="none"
            autoCorrect="off"
            spellCheck={false}
            inputMode="url"
            enterKeyHint="go"
          />
        </form>
        {looking && <p className="muted" role="status">Looking…</p>}
        {!typed && (
          <button className="quiet" onClick={() => setTyped(PUBLIC_SERVER)}>No server yet? Use {PUBLIC_SERVER}</button>
        )}
        {problem && <p className="problem" role="alert">{problem}</p>}

        {server?.oauth && (
          <div className="ways">
            {askClientId && (
              <input
                className="field"
                value={clientId}
                onChange={(e) => setClientId(e.target.value)}
                placeholder="Client ID from the server’s owner"
                aria-label="Client ID"
                autoCapitalize="none"
                autoCorrect="off"
                spellCheck={false}
              />
            )}
            <button className="primary wide" disabled={busy || (askClientId && !clientId.trim())} onClick={() => oauth(false)}>
              {busy ? "Opening…" : `Continue to ${server.name}`}
            </button>
            {server.canRegister && <button className="secondary" disabled={busy} onClick={() => oauth(true)}>Create an account</button>}
          </div>
        )}
        {server && server.providers.length > 0 && (
          <div className="ways">
            {server.providers.map(({ id, name }) => (
              <button key={id} className={server.password ? "secondary" : "primary wide"} disabled={busy} onClick={() => browse({ kind: "provider", id })}>
                Continue with {name}
              </button>
            ))}
          </div>
        )}
        {server?.password && (
          <PasswordForm key={server.name} username={server.username ?? ""} busy={busy} onSubmit={(u, p) => run(() => device.signIn.password(u, p))} />
        )}
        {server && !server.oauth && !server.password && !server.providers.length && (
          <p className="problem" role="alert">{server.name} doesn’t offer a way to sign in that works here.</p>
        )}
      </div>
    </section>
  );
}

function PasswordForm({ username: given, busy, onSubmit }: { username: string; busy: boolean; onSubmit(username: string, password: string): void }) {
  const [username, setUsername] = useState(given);
  const [password, setPassword] = useState("");
  return (
    <form
      className="ways"
      onSubmit={(e) => {
        e.preventDefault();
        onSubmit(username, password);
      }}
    >
      <input
        className="field"
        value={username}
        onChange={(e) => setUsername(e.target.value)}
        placeholder="Username"
        aria-label="Username"
        autoComplete="username"
        autoCapitalize="none"
        autoCorrect="off"
        spellCheck={false}
      />
      <input
        className="field"
        type="password"
        value={password}
        onChange={(e) => setPassword(e.target.value)}
        placeholder="Password"
        aria-label="Password"
        autoComplete="current-password"
      />
      <button className="primary wide" disabled={busy || !username.trim() || !password}>{busy ? "Signing in…" : "Sign in"}</button>
    </form>
  );
}

function InBrowser({ server }: { server: string }) {
  const cancel = () => void device.signIn.cancel();
  useBack(true, cancel);
  return (
    <section className="screen ask" aria-label="Finish in your browser">
      <h1>Finish in your browser</h1>
      <p className="muted">Sign in on {server}’s page. You’ll come straight back here afterwards.</p>
      <button className="secondary" onClick={cancel}>Cancel</button>
    </section>
  );
}
