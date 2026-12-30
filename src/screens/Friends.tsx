import { useState, type Ref } from "react";
import { useBack } from "../hooks/useBack";
import { Back, Close, Gear, More, Plus } from "../icons";
import { device, explain, type AccountState, type Friend, type Invite } from "../lib/device";
import { initial, status } from "../lib/words";
import { Sheet } from "./Sheet";

export function Friends({ ref, open, account, onChoose, onMore, onPage, onProblem, onClose }: {
  ref: Ref<HTMLElement>;
  open: boolean;
  account: AccountState | null;
  onChoose(friend: Friend): void;
  onMore(friend: Friend): void;
  onPage(page: "add" | "settings"): void;
  onProblem(problem: string): void;
  onClose(): void;
}) {
  const [declining, setDeclining] = useState<Invite | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  useBack(open, onClose);

  const answer = async (invite: Invite, how: () => Promise<void>) => {
    setBusy(invite.room);
    setDeclining(null);
    await how().catch((error) => onProblem(explain(error)));
    setBusy(null);
  };

  const { friends = [], invites = [], connection = "connecting", synced = false } = account ?? {};
  return (
    <>
      <section ref={ref} className="screen friends" aria-label="Friends" inert={!open}>
        <header>
          <h1>Friends</h1>
          <button className="round plain" aria-label="Settings" disabled={!account} onClick={() => onPage("settings")}><Gear /></button>
          <button className="round plain" aria-label="Add a friend" disabled={!account} onClick={() => onPage("add")}><Plus /></button>
          <button className="round plain flipped" aria-label="Back to camera" onClick={onClose}><Back /></button>
        </header>
        {connection === "offline" && <p className="strip">You’re offline. Everything catches up once you’re back.</p>}

        <div className="scroll">
          {invites.length > 0 && (
            <ul aria-label="Wants to be friends">
              {invites.map((invite) => (
                <li key={invite.room} className="row">
                  <span className="face" aria-hidden="true">{initial(invite.name)}</span>
                  <span className="grow">
                    {invite.name}
                    <small>{invite.from}</small>
                  </span>
                  <button className="small" disabled={busy === invite.room} onClick={() => answer(invite, () => device.friends.accept(invite.room))}>
                    {busy === invite.room ? "Adding…" : "Accept"}
                  </button>
                  <button className="round plain" aria-label={`Decline ${invite.name}`} disabled={busy === invite.room} onClick={() => setDeclining(invite)}>
                    <Close />
                  </button>
                </li>
              ))}
            </ul>
          )}
          {friends.length > 0 && (
            <ul aria-label="Friends">
              {friends.map((friend) => (
                <li key={friend.id} className="row">
                  <button className="row grow" onClick={() => onChoose(friend)}>
                    <span className="face" data-new={friend.waiting.length > 0} aria-hidden="true">{initial(friend.name)}</span>
                    <span className="grow">
                      {friend.name}
                      <small data-kind={friend.waiting.length ? "new" : friend.activity?.kind}>{status(friend, connection)}</small>
                    </span>
                  </button>
                  <button className="round plain" aria-label={`More about ${friend.name}`} onClick={() => onMore(friend)}><More /></button>
                </li>
              ))}
            </ul>
          )}
          {!friends.length && !invites.length && (
            synced ? (
              <div className="empty">
                <p>Nobody here yet. Add someone to send them your first photo.</p>
                <button className="primary" onClick={() => onPage("add")}>Add a friend</button>
              </div>
            ) : (
              <p className="empty">Finding your friends…</p>
            )
          )}
        </div>
      </section>
      {declining && (
        <Sheet label={`Decline ${declining.name}`} onClose={() => setDeclining(null)}>
          <h2>Decline {declining.name}?</h2>
          <p className="muted">They won’t be told. Blocking also hides anything else they send you, in every Matrix app you use.</p>
          <button className="secondary" onClick={() => answer(declining, () => device.friends.decline(declining.room, false))}>Decline</button>
          <button className="secondary danger" onClick={() => answer(declining, () => device.friends.decline(declining.room, true))}>
            Decline and block
          </button>
        </Sheet>
      )}
    </>
  );
}
