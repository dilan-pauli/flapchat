import { useEffect, useState } from "react";
import { device, explain, type AccountState, type Person } from "../lib/device";
import { initial } from "../lib/words";
import { Page } from "./Page";

const PAUSE_MS = 350;

export function AddFriend({ account, onClose }: { account: AccountState; onClose(): void }) {
  const [typed, setTyped] = useState("");
  const [people, setPeople] = useState<Person[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [adding, setAdding] = useState<string | null>(null);

  useEffect(() => {
    setPeople(null);
    setProblem(null);
    const wanted = typed.trim();
    // Half an ID isn't worth asking about.
    if (wanted.length < 2 || (wanted.startsWith("@") && !/:.+/.test(wanted))) return;
    let current = true;
    const timer = setTimeout(async () => {
      try {
        const found = await device.friends.find(wanted);
        if (current) setPeople(found);
      } catch (error) {
        if (current) setProblem(explain(error));
      }
    }, PAUSE_MS);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [typed]);

  const add = async (person: Person) => {
    setAdding(person.id);
    setProblem(null);
    try {
      await device.friends.add(person.id);
    } catch (error) {
      setProblem(explain(error));
    }
    setAdding(null);
  };

  return (
    <Page title="Add a friend" onClose={onClose}>
      <input
        className="field"
        value={typed}
        onChange={(e) => setTyped(e.target.value)}
        placeholder="Name, or @friend:example.org"
        aria-label="Name or Matrix ID"
        autoCapitalize="none"
        autoCorrect="off"
        autoFocus
      />
      {problem && <p className="problem" role="alert">{problem}</p>}
      {people?.length === 0 && (
        <p className="muted">Nobody by that name on your server. For anyone on another server, type their whole ID.</p>
      )}
      <ul aria-label="People found">
        {people?.map((person) => {
          const friend = account.friends.find((f) => f.id === person.id);
          return (
            <li key={person.id} className="row">
              <span className="face" aria-hidden="true">{initial(person.name)}</span>
              <span className="grow">
                {person.name}
                <small>{person.id}</small>
              </span>
              {friend ? (
                <span className="muted">{friend.accepted ? "Friends" : "Asked"}</span>
              ) : (
                <button className="small" aria-label={`Add ${person.name}`} disabled={!!adding} onClick={() => add(person)}>
                  {adding === person.id ? "Adding…" : "Add"}
                </button>
              )}
            </li>
          );
        })}
      </ul>
      <div className="card">
        <p>
          Or let them add you
          <small>{account.id}</small>
        </p>
        <button className="small" onClick={() => void device.share(account.id)}>Share</button>
      </div>
      <p className="muted">Friends need this app too. In other Matrix apps your photos won’t show up.</p>
    </Page>
  );
}
