import type { CameraState, Device, Outgoing, SnapSummary } from "./device";

/**
 * A stand-in for the phone: the webcam sits behind the page the way the native camera does, and
 * sent snaps come straight back to the inbox. Never used in the app itself.
 */
const video = Object.assign(document.createElement("video"), { muted: true, playsInline: true, autoplay: true });
const still = document.createElement("canvas");
for (const layer of [video, still]) {
  layer.style.cssText = "position:fixed;inset:0;width:100%;height:100%;object-fit:cover;z-index:-1;background:#14110f";
}
still.hidden = true;
document.body.prepend(video, still);

const pageLoadedAt = performance.now();
const shots = new Map<number, HTMLCanvasElement>();
const inbox: (SnapSummary & { url: string })[] = [];
const changed = new Set<() => void>();
const ready = new Set<(ms: number) => void>();
let nextShot = 1;
let nextSnap = 1;
let front = false;
let coldStartMs: number | null = null;

const state = (): CameraState => ({ allowed: true, streaming: !!video.srcObject, front, canFlip: true, coldStartMs });

async function start() {
  (video.srcObject as MediaStream | null)?.getTracks().forEach((track) => track.stop());
  video.srcObject = await navigator.mediaDevices.getUserMedia({
    video: { facingMode: front ? "user" : "environment", width: 1920, height: 1080 },
  });
  await video.play();
  video.style.transform = front ? "scaleX(-1)" : "";
  coldStartMs ??= Math.round(performance.now() - pageLoadedAt);
  ready.forEach((listener) => listener(coldStartMs!));
  return state();
}

/** Copies exactly the part of the picture that `object-fit: cover` shows. */
function freeze(into: HTMLCanvasElement) {
  const scale = Math.max(innerWidth / video.videoWidth, innerHeight / video.videoHeight);
  const width = innerWidth / scale;
  const height = innerHeight / scale;
  into.width = Math.round(innerWidth * devicePixelRatio);
  into.height = Math.round(innerHeight * devicePixelRatio);
  const context = into.getContext("2d")!;
  if (front) context.setTransform(-1, 0, 0, 1, into.width, 0);
  context.drawImage(
    video,
    (video.videoWidth - width) / 2,
    (video.videoHeight - height) / 2,
    width,
    height,
    0,
    0,
    into.width,
    into.height,
  );
}

async function compose({ shot, caption }: Outgoing): Promise<string> {
  const photo = shots.get(shot);
  if (!photo) throw new Error("that photo is no longer available");
  shots.delete(shot);
  const context = photo.getContext("2d")!;
  context.resetTransform();
  if (caption) {
    const bar = new Image();
    bar.src = `data:image/png;base64,${caption.png}`;
    await bar.decode();
    context.drawImage(bar, 0, caption.top * photo.height, photo.width, (bar.height * photo.width) / bar.width);
  }
  const blob = await new Promise<Blob | null>((done) => photo.toBlob(done, "image/jpeg", 0.88));
  return URL.createObjectURL(blob!);
}

function on<T>(listeners: Set<T>, listener: T) {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}

export const browser: Device = {
  native: false,
  camera: {
    state: async () => state(),
    permission: async () => (await navigator.permissions.query({ name: "camera" as PermissionName })).state === "granted" ? "granted" : "ask",
    requestPermission: async () => {
      try {
        await start();
        return "granted";
      } catch {
        return "denied";
      }
    },
    start,
    flip: () => {
      front = !front;
      return start();
    },
    shoot: async () => {
      const startedAt = performance.now();
      const shot = document.createElement("canvas");
      freeze(shot);
      still.width = shot.width;
      still.height = shot.height;
      still.getContext("2d")!.drawImage(shot, 0, 0);
      still.hidden = false;
      const id = nextShot++;
      shots.set(id, shot);
      return { id, frozenMs: Math.round(performance.now() - startedAt) };
    },
    live: async () => void (still.hidden = true),
    discard: async (id) => {
      shots.delete(id);
      still.hidden = true;
    },
    onReady: (listener) => on(ready, listener),
  },
  snaps: {
    send: async (snap) => {
      const url = await compose(snap);
      for (const from of snap.to) {
        inbox.unshift({ id: String(nextSnap++), from, seconds: snap.seconds, opened: false, url });
      }
      changed.forEach((listener) => listener());
    },
    inbox: async () => inbox.filter((s) => !s.opened).map(({ url: _, ...summary }) => summary),
    photoUrl: (id) => inbox.find((s) => s.id === id)?.url ?? "",
    reveal: async (id) => {
      const snap = inbox.find((s) => s.id === id && !s.opened);
      if (snap) snap.opened = true;
      return !!snap;
    },
    burn: async (id) => {
      const index = inbox.findIndex((s) => s.id === id);
      if (index >= 0) inbox.splice(index, 1);
      changed.forEach((listener) => listener());
    },
    onChange: (listener) => on(changed, listener),
  },
  insets: { current: async () => ({ top: 0, bottom: 0, keyboard: 0 }), onChange: () => () => {} },
  appName: async () => "View Once",
  openAppSettings: async () => {},
  leave: async () => {},
  diagnostics: {
    https: async () => "not available in a browser",
    storage: async () => false,
    returnLink: async () => {},
    onReturn: () => () => {},
  },
};
