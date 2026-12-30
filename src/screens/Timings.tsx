import { useEffect, useState, useSyncExternalStore } from "react";
import { device } from "../lib/device";
import { TARGETS, timing, type Mark } from "../lib/timing";

const MARKS = Object.keys(TARGETS) as Mark[];
const snapshot = () => MARKS.map((mark) => timing.latest(mark) ?? "–").join("|");

/** For test builds only: how fast things really were, and checks that need a real phone. */
export function Timings() {
  const values = useSyncExternalStore(timing.subscribe, snapshot).split("|");
  const [open, setOpen] = useState(false);
  const [frame, setFrame] = useState(0);
  const [server, setServer] = useState("");
  const [results, setResults] = useState<Record<string, string>>({});

  useEffect(() => {
    const timer = setInterval(() => setFrame(timing.takeWorstFrame()), 1000);
    return () => clearInterval(timer);
  }, []);
  useEffect(() => device.diagnostics.onReturn(() => setResults((r) => ({ ...r, link: "Came back ✓" }))), []);

  const run = async (name: string, check: () => Promise<string>) => {
    setResults((r) => ({ ...r, [name]: "Checking…" }));
    const result = await check().catch((error: unknown) => `Failed: ${String(error)}`);
    setResults((r) => ({ ...r, [name]: result }));
  };

  return (
    <aside className="timings" onPointerDown={(e) => e.stopPropagation()} onClick={(e) => e.stopPropagation()}>
      <button className="pill" aria-expanded={open} onClick={() => setOpen(!open)}>
        slowest frame <b data-over={frame > 34}>{frame} ms</b>
      </button>
      {open && (
        <div className="timings-panel">
          <table>
            <tbody>
              {MARKS.map((mark, i) => (
                <tr key={mark}>
                  <th scope="row">{TARGETS[mark].label}</th>
                  <td data-over={Number(values[i]) > TARGETS[mark].ms}>{values[i]}</td>
                  <td>≤ {TARGETS[mark].ms} ms</td>
                </tr>
              ))}
            </tbody>
          </table>
          <form onSubmit={(e) => (e.preventDefault(), void run("https", () => device.diagnostics.https(server)))}>
            <input
              value={server}
              onChange={(e) => setServer(e.target.value)}
              placeholder="matrix.example.org"
              aria-label="Homeserver address"
              autoCapitalize="none"
              autoCorrect="off"
              inputMode="url"
            />
            <button disabled={!server.trim()}>Check HTTPS</button>
          </form>
          <output>{results.https}</output>
          <button onClick={() => run("storage", async () => ((await device.diagnostics.storage()) ? "Secure storage works ✓" : "Secure storage failed"))}>
            Check storage
          </button>
          <output>{results.storage}</output>
          <button onClick={() => run("link", async () => (await device.diagnostics.returnLink(), "Waiting…"))}>
            Check sign-in link
          </button>
          <output>{results.link}</output>
        </div>
      )}
    </aside>
  );
}
