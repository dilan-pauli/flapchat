import { useState } from "react";
import { Check, Plus, Send } from "../icons";
import type { AccountState } from "../lib/device";
import { initial } from "../lib/words";
import { Sheet } from "./Sheet";

export function SendTo({ account, onCancel, onAdd, onSend }: {
  account: AccountState | null;
  onCancel(): void;
  onAdd(): void;
  onSend(to: string[]): void;
}) {
  const [chosen, setChosen] = useState<string[]>([]);
  const toggle = (id: string) => setChosen((c) => (c.includes(id) ? c.filter((x) => x !== id) : [...c, id]));
  const friends = account?.friends ?? [];

  return (
    <Sheet label="Send to" onClose={onCancel}>
      <h2>Send to</h2>
      <ul>
        {friends.map(({ id, name, accepted }) => (
          <li key={id}>
            <button className="row" role="checkbox" aria-checked={chosen.includes(id)} aria-label={name} onClick={() => toggle(id)}>
              <span className="face" aria-hidden="true">{initial(name)}</span>
              <span className="grow">
                {name}
                {!accepted && <small>Gets it once they accept</small>}
              </span>
              <span className="tick">{chosen.includes(id) && <Check />}</span>
            </button>
          </li>
        ))}
        {!friends.length && !account?.synced && <li className="empty">Finding your friends…</li>}
        {account && (
          <li>
            <button className="row" onClick={onAdd}>
              <span className="face"><Plus /></span>
              <span className="grow">Add a friend</span>
            </button>
          </li>
        )}
      </ul>
      <button className="primary wide" disabled={!chosen.length} onClick={() => onSend(chosen)}>
        {chosen.length > 1 ? `Send to ${chosen.length} people` : "Send"} <Send />
      </button>
    </Sheet>
  );
}
