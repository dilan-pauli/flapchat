import { useState } from "react";
import { device, explain, type AccountState, type Friend } from "../lib/device";
import { status } from "../lib/words";
import { Sheet } from "./Sheet";

export function FriendSheet({ friend, connection, onProblem, onClose }: {
  friend: Friend;
  connection: AccountState["connection"];
  onProblem(problem: string): void;
  onClose(): void;
}) {
  const [removing, setRemoving] = useState(false);
  const run = (action: () => Promise<void>) => {
    onClose();
    action().catch((error) => onProblem(explain(error)));
  };

  if (removing) {
    return (
      <Sheet label={`Remove ${friend.name}`} onClose={() => setRemoving(false)}>
        <h2>Remove {friend.name}?</h2>
        <p className="muted">
          Unopened photos from them are discarded. Blocking also hides anything else they send you, in every Matrix app you use.
        </p>
        <button className="secondary" onClick={() => run(() => device.friends.remove(friend.id, false))}>Remove</button>
        <button className="secondary danger" onClick={() => run(() => device.friends.remove(friend.id, true))}>Remove and block</button>
      </Sheet>
    );
  }

  const failed = friend.activity?.kind === "failed";
  return (
    <Sheet label={friend.name} onClose={onClose}>
      <h2>{friend.name}</h2>
      <p className="muted">{friend.id}</p>
      <p>{failed ? `Your photo couldn’t be sent. ${friend.activity!.reason ?? ""}` : status(friend, connection)}</p>
      {failed && (
        <>
          <button className="primary wide" onClick={() => run(() => device.photos.retry(friend.id))}>Try again</button>
          <button className="secondary" onClick={() => run(() => device.photos.discardFailed(friend.id))}>Discard the photo</button>
        </>
      )}
      <button className="secondary danger" onClick={() => setRemoving(true)}>Remove or block</button>
    </Sheet>
  );
}
