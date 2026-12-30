import { useState } from "react";
import { useBack } from "../hooks/useBack";
import { Check, Send } from "../icons";

export interface Friend {
  id: string;
  name: string;
}

export function SendTo({ friends, onCancel, onSend }: { friends: Friend[]; onCancel(): void; onSend(to: string[]): void }) {
  const [chosen, setChosen] = useState<string[]>([]);
  useBack(true, onCancel);
  const toggle = (id: string) => setChosen((c) => (c.includes(id) ? c.filter((x) => x !== id) : [...c, id]));

  return (
    <div className="sheet-area" onClick={onCancel}>
      <section className="sheet" role="dialog" aria-label="Send to" onClick={(e) => e.stopPropagation()}>
        <h2>Send to</h2>
        <ul>
          {friends.map(({ id, name }) => (
            <li key={id}>
              <button className="row" role="checkbox" aria-checked={chosen.includes(id)} onClick={() => toggle(id)}>
                <span className="face" aria-hidden="true">{name[0]}</span>
                <span className="grow">{name}</span>
                <span className="tick">{chosen.includes(id) && <Check />}</span>
              </button>
            </li>
          ))}
        </ul>
        <button className="primary wide" disabled={!chosen.length} onClick={() => onSend(chosen)}>
          {chosen.length > 1 ? `Send to ${chosen.length} people` : "Send"} <Send />
        </button>
      </section>
    </div>
  );
}
