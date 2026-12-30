import { useCallback, useEffect, useRef, useState } from "react";
import { useInbox } from "./hooks/useInbox";
import { useKeyboard } from "./hooks/useInsets";
import { useSwipe } from "./hooks/useSwipe";
import { Flip, Tray } from "./icons";
import { device, type CameraState, type Permission, type Shot, type SnapSummary } from "./lib/device";
import { TIMING, timing } from "./lib/timing";
import { AllowCamera } from "./screens/AllowCamera";
import { Editor, type Draft } from "./screens/Editor";
import { Inbox } from "./screens/Inbox";
import { SendTo } from "./screens/SendTo";
import { Timings } from "./screens/Timings";
import { Viewer } from "./screens/Viewer";

/** Stand-ins until accounts arrive. Everything sent to them comes back to this phone. */
const FRIENDS = ["Alex", "Robin", "Sam"].map((name) => ({ id: name, name }));
const DOUBLE_TAP_MS = 280;

interface Viewing {
  snap: SnapSummary;
  photo: HTMLImageElement;
}

export function App() {
  const keyboard = useKeyboard();
  const inbox = useInbox();
  const [permission, setPermission] = useState<Permission | null>(null);
  const [camera, setCamera] = useState<CameraState | null>(null);
  const [shot, setShot] = useState<Shot | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [inboxOpen, setInboxOpen] = useState(false);
  const [viewing, setViewing] = useState<Viewing | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const surface = useRef<HTMLDivElement>(null);
  const panel = useRef<HTMLElement>(null);
  const shooting = useRef(false);
  const lastTap = useRef(0);

  useEffect(() => {
    const live = (ms: number) => {
      timing.record("start", ms);
      void device.camera.state().then(setCamera);
    };
    const stop = device.camera.onReady(live);
    void (async () => {
      const allowed = await device.camera.permission();
      setPermission(allowed);
      if (allowed !== "granted") return;
      // On a phone the camera is usually running before this page has loaded.
      const state = await device.camera.state();
      setCamera(state.streaming ? state : await device.camera.start());
      if (state.coldStartMs) timing.record("start", state.coldStartMs);
    })();
    return stop;
  }, []);

  useEffect(() => {
    if (!notice) return;
    const timer = setTimeout(() => setNotice(null), 4000);
    return () => clearTimeout(timer);
  }, [notice]);

  const idle = permission === "granted" && !shot && !viewing;
  useSwipe(surface, panel, inboxOpen, idle, setInboxOpen);

  const shoot = async (tappedAt: number) => {
    if (shooting.current || !idle || inboxOpen) return;
    shooting.current = true;
    try {
      const taken = await device.camera.shoot();
      setShot(taken);
      timing.record("freeze", taken.frozenMs);
      timing.afterPaint(() => timing.record("shutter", performance.now() - tappedAt));
    } catch {
      setNotice("The camera isn't ready yet. Try again.");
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
    const startedAt = performance.now();
    // Deliberately not awaited: finishing and sending carry on while you take the next one.
    device.snaps
      .send({ shot: shot.id, caption: draft.caption, seconds: draft.seconds, to })
      .catch(() => setNotice("That photo couldn't be sent."));
    void device.camera.live();
    setShot(null);
    setDraft(null);
    timing.afterPaint(() => timing.record("send", performance.now() - startedAt));
  };

  const open = async (snap: SnapSummary, tappedAt: number) => {
    let photo: HTMLImageElement | null;
    try {
      photo = await inbox.open(snap.id);
    } catch {
      return setNotice("That photo couldn't be opened. It's still here, so try again.");
    }
    if (!photo) return;
    setViewing({ snap, photo });
    timing.afterPaint(() => timing.record("open", performance.now() - tappedAt));
  };

  const close = useCallback(() => {
    if (viewing) inbox.burn(viewing.snap.id);
    setViewing(null);
  }, [viewing, inbox.burn]);

  if (permission === null) return null;
  if (permission !== "granted") {
    return (
      <AllowCamera
        denied={permission === "denied"}
        onAllow={async () => {
          const result = await device.camera.requestPermission();
          setPermission(result);
          if (result === "granted") setCamera(await device.camera.start());
        }}
      />
    );
  }

  return (
    <div ref={surface} className="surface">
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
            <button className="round" aria-label={`Inbox, ${inbox.snaps.length} waiting`} onClick={() => setInboxOpen(true)}>
              <Tray />
              {inbox.snaps.length > 0 && <span className="count">{inbox.snaps.length}</span>}
            </button>
            {/* Fires on touch, not on release: the moment you meant is the moment you press. */}
            <button
              className="shutter"
              aria-label="Take photo"
              onPointerDown={(e) => e.isPrimary && void shoot(e.timeStamp)}
              onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && void shoot(e.timeStamp)}
            />
            <button className="round" aria-label="Switch camera" disabled={!camera?.canFlip} onClick={flip}><Flip /></button>
          </div>
        </section>
      )}

      {shot && <Editor key={shot.id} keyboard={keyboard} onDiscard={discard} onNext={setDraft} />}
      {draft && <SendTo friends={FRIENDS} onCancel={() => setDraft(null)} onSend={send} />}

      <Inbox ref={panel} open={inboxOpen} snaps={inbox.snaps} onOpen={open} onClose={() => setInboxOpen(false)} />
      {viewing && <Viewer photo={viewing.photo} from={viewing.snap.from} seconds={viewing.snap.seconds} onDone={close} />}

      {notice && <p className="notice" role="status">{notice}</p>}
      {TIMING && !viewing && <Timings />}
    </div>
  );
}
