import { useCallback, useEffect, useRef, useState } from "react";
import { usePhotos } from "../hooks/usePhotos";
import { useSwipe } from "../hooks/useSwipe";
import { Flip, Tray } from "../icons";
import { device, explain, type AccountState, type CameraState, type Friend, type Shot } from "../lib/device";
import { settings } from "../lib/settings";
import { AddFriend } from "./AddFriend";
import { Editor, type Draft } from "./Editor";
import { Expired } from "./Expired";
import { FriendSheet } from "./FriendSheet";
import { Friends } from "./Friends";
import { SendTo } from "./SendTo";
import { Settings } from "./Settings";
import { Sheet } from "./Sheet";
import { Viewer } from "./Viewer";

const DOUBLE_TAP_MS = 280;
/** How long a tapped notification's photo may still take to arrive and open by itself. */
const ARRIVAL_MS = 8000;
const NOBODY: Friend[] = [];

interface Viewing {
  id: string;
  friend: Friend;
  seconds: number;
  image: HTMLImageElement;
}

/** The camera, and everything reached from it. `account` is null for a moment after launch. */
export function Home({ account, keyboard }: { account: AccountState | null; keyboard: number }) {
  const friends = account?.friends ?? NOBODY;
  const photos = usePhotos(friends);
  const [camera, setCamera] = useState<CameraState | null>(null);
  const [shot, setShot] = useState<Shot | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [listOpen, setListOpen] = useState(false);
  const [page, setPage] = useState<"add" | "settings" | null>(null);
  const [chosen, setChosen] = useState<string | null>(null);
  const [viewing, setViewing] = useState<Viewing | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [offering, setOffering] = useState(false);
  /** Whose photo to show as soon as it's here. */
  const [expected, setExpected] = useState<string | null>(null);

  const surface = useRef<HTMLDivElement>(null);
  const panel = useRef<HTMLElement>(null);
  const shooting = useRef(false);
  const opening = useRef(false);
  const lastTap = useRef(0);

  useEffect(() => {
    const stop = device.camera.onReady(() => void device.camera.state().then(setCamera));
    void (async () => {
      // On a phone the camera is usually running before this page has loaded.
      const state = await device.camera.state();
      setCamera(state.streaming ? state : await device.camera.start());
    })().catch(() => setNotice("The camera won’t start. Close other apps that use it, then try again."));
    return stop;
  }, []);

  useEffect(() => {
    if (!notice) return;
    const timer = setTimeout(() => setNotice(null), 4000);
    return () => clearTimeout(timer);
  }, [notice]);

  const signedIn = account?.id;
  useEffect(() => {
    if (!signedIn) return;
    void device.notifications.state().then((state) => setOffering(state === "ask" && !settings.get().notificationsAsked));
  }, [signedIn]);

  const answerOffer = (yes: boolean) => {
    settings.set({ notificationsAsked: true });
    setOffering(false);
    if (yes) void device.notifications.turnOn();
  };

  const idle = !shot && !viewing && !page && !chosen;
  useSwipe(surface, panel, listOpen, idle, setListOpen);

  const shoot = async () => {
    if (shooting.current || !idle || listOpen) return;
    shooting.current = true;
    try {
      setShot(await device.camera.shoot());
    } catch {
      setNotice("The camera isn’t ready yet. Try again.");
    } finally {
      shooting.current = false;
    }
  };

  const flip = async () => setCamera(await device.camera.flip());

  const discard = () => {
    if (shot) void device.camera.discard(shot.id);
    setShot(null);
    setDraft(null);
  };

  const send = (to: string[]) => {
    if (!shot || !draft) return;
    // Deliberately not awaited: finishing and sending carry on while you take the next one.
    device.photos
      .send({ shot: shot.id, caption: draft.caption, seconds: draft.seconds, to })
      .catch((error) => setNotice(`That photo wasn’t sent. ${explain(error)}`));
    void device.camera.live();
    setShot(null);
    setDraft(null);
  };

  /** Opens someone's oldest unopened photo. Returns whether there was one to show. */
  const open = async (friend: Friend): Promise<boolean> => {
    const photo = photos.next(friend);
    if (!photo?.ready || opening.current) return false;
    opening.current = true;
    try {
      const image = await photos.open(photo);
      if (image) setViewing({ id: photo.id, friend, seconds: photo.seconds, image });
      return !!image;
    } catch {
      setNotice("That photo couldn’t be opened. It’s still here, so try again.");
      return false;
    } finally {
      opening.current = false;
    }
  };

  useEffect(() => device.notifications.onOpened(setExpected), []);
  useEffect(() => {
    if (!expected || !signedIn) return;
    // Nothing takes you away from a photo you've just taken.
    if (shot || viewing) return setExpected(null);
    setPage(null);
    setChosen(null);
    setListOpen(true);
    const timer = setTimeout(() => setExpected(null), ARRIVAL_MS);
    return () => clearTimeout(timer);
  }, [expected, signedIn]);
  useEffect(() => {
    const friend = expected && idle && friends.find((f) => f.id === expected);
    if (!friend || !photos.next(friend)?.ready) return;
    setExpected(null);
    void open(friend);
  }, [expected, idle, friends]);

  const choose = (friend: Friend) => {
    const photo = photos.next(friend);
    if (!photo) setChosen(friend.id);
    else if (photo.ready) void open(friend);
    else setNotice(account?.connection === "offline" ? "You’re offline, so that photo hasn’t arrived yet." : "That photo is still on its way.");
  };

  const close = useCallback(() => {
    if (viewing) void device.photos.close(viewing.id);
    setViewing(null);
  }, [viewing]);

  /** A tap moves on to their next photo. Running out of time doesn't, in case nobody's looking. */
  const advance = async () => {
    if (!viewing || opening.current) return;
    const latest = friends.find((f) => f.id === viewing.friend.id);
    const shown = viewing.id;
    if (latest && (await open(latest))) void device.photos.close(shown);
    else close();
  };

  const waiting = friends.reduce((sum, f) => sum + f.waiting.length, 0) + (account?.invites.length ?? 0);
  const chosenFriend = friends.find((f) => f.id === chosen);

  return (
    // Touching anything means you've moved on, and a photo mustn't open under your finger.
    <div ref={surface} className="surface" onPointerDownCapture={() => setExpected(null)}>
      {!shot && (
        <section
          className="screen camera"
          aria-label="Camera"
          onClick={(e) => {
            if (e.timeStamp - lastTap.current < DOUBLE_TAP_MS && camera?.canFlip) void flip();
            lastTap.current = e.timeStamp;
          }}
        >
          <div className="bottom-bar" onClick={(e) => e.stopPropagation()}>
            <button className="round" aria-label={`Friends, ${waiting} waiting`} onClick={() => setListOpen(true)}>
              <Tray />
              {waiting > 0 && <span className="count">{waiting}</span>}
            </button>
            {/* Fires on touch, not on release: the moment you meant is the moment you press. */}
            <button
              className="shutter"
              aria-label="Take photo"
              onPointerDown={(e) => e.isPrimary && void shoot()}
              onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && void shoot()}
            />
            <button className="round" aria-label="Switch camera" disabled={!camera?.canFlip} onClick={flip}><Flip /></button>
          </div>
        </section>
      )}

      {shot && <Editor key={shot.id} keyboard={keyboard} onDiscard={discard} onNext={setDraft} />}
      {draft && <SendTo account={account} onCancel={() => setDraft(null)} onAdd={() => setPage("add")} onSend={send} />}

      <Friends
        ref={panel}
        open={listOpen}
        account={account}
        onChoose={choose}
        onMore={(friend) => setChosen(friend.id)}
        onPage={setPage}
        onProblem={setNotice}
        onClose={() => setListOpen(false)}
      />
      {account && page === "add" && <AddFriend account={account} onClose={() => setPage(null)} />}
      {account && page === "settings" && <Settings account={account} onClose={() => setPage(null)} />}
      {account && chosenFriend && (
        <FriendSheet friend={chosenFriend} connection={account.connection} onProblem={setNotice} onClose={() => setChosen(null)} />
      )}
      {viewing && (
        <Viewer key={viewing.id} image={viewing.image} from={viewing.friend.name} seconds={viewing.seconds} onTap={advance} onDone={close} />
      )}

      {offering && idle && !listOpen && !account?.expired && (
        <Sheet label="Notifications" onClose={() => answerOffer(false)}>
          <h2>Know when a photo arrives?</h2>
          <p className="muted">You’ll hear about new photos and friend requests, even with the app closed.</p>
          <button className="primary wide" onClick={() => answerOffer(true)}>Turn on notifications</button>
          <button className="quiet" onClick={() => answerOffer(false)}>Not now</button>
        </Sheet>
      )}
      {account?.expired && !viewing && <Expired />}
      {notice && <p className="notice" role="status">{notice}</p>}
    </div>
  );
}
