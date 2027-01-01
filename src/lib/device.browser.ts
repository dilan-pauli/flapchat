import type { AccountState, AppState, CameraState, Device, Failure, Friend, Notifications, Outgoing, ServerInfo } from "./device";

/**
 * A stand-in for the phone: the webcam sits behind the page the way the native camera does, and
 * whoever you send a photo to sends it straight back. Never used in the app itself.
 *
 * Starts signed in. Add `?new` to the address for a first launch, and `?push=` with one of the
 * notification states to begin with that one.
 */
const video = Object.assign(document.createElement("video"), { muted: true, playsInline: true, autoplay: true });
const still = document.createElement("canvas");
for (const layer of [video, still]) {
  layer.style.cssText = "position:fixed;inset:0;width:100%;height:100%;object-fit:cover;z-index:-1;background:#14110f";
}
still.hidden = true;
document.body.prepend(video, still);

const shots = new Map<number, HTMLCanvasElement>();
const changed = new Set<(state: AppState) => void>();
const ready = new Set<() => void>();
const urls = new Map<string, string>();
let nextShot = 1;
let nextPhoto = 1;
let front = false;

const state = (): CameraState => ({ allowed: true, streaming: !!video.srcObject, front, canFlip: true });

const friend = (name: string, more?: Partial<Friend>): Friend => ({
  id: `@${name.toLowerCase()}:example.org`,
  name,
  accepted: true,
  waiting: [],
  activity: null,
  ...more,
});
const minutesAgo = (minutes: number) => Date.now() - minutes * 60_000;
const newAccount = (id: string): AccountState => ({
  id,
  server: id.split(":")[1]!,
  connection: "online",
  synced: true,
  expired: false,
  recovery: "ready",
  reachable: true,
  friends: [],
  invites: [],
});

const app: AppState = { phase: "signedOut", inBrowser: false, problem: null, account: null };
const query = new URLSearchParams(location.search);
let notifications = (query.get("push") ?? (query.has("new") ? "ask" : "on")) as Notifications;
if (!query.has("new")) {
  app.phase = "signedIn";
  app.account = {
    ...newAccount("@me:example.org"),
    friends: [
      friend("Alex", { activity: { kind: "opened", at: minutesAgo(4), reason: null } }),
      friend("Robin"),
      friend("Sam", { accepted: false }),
    ],
    invites: [{ room: "!kim:example.org", from: "@kim:example.org", name: "Kim" }],
  };
}

function publish() {
  const copy = structuredClone(app);
  changed.forEach((listener) => listener(copy));
}

const fail = (message: string, needsClientId = false): never => {
  throw { message, needsClientId } satisfies Failure;
};
const soon = (ms = 250) => new Promise((done) => setTimeout(done, ms));
const account = () => app.account ?? fail("You’ve been signed out. Please sign in again.");
const find = (id: string) => account().friends.find((f) => f.id === id);

/** One server for each way of signing in. */
const SERVERS: Record<string, Partial<ServerInfo>> = {
  "example.org": { password: true, providers: [{ id: "work", name: "Example Inc" }] },
  "matrix.org": { oauth: true, canRegister: true },
  "closed.example.org": { oauth: true },
};
let server = "example.org";

function signIn(username: string, recovery: AccountState["recovery"]) {
  Object.assign(app, { phase: "signedIn", inBrowser: false, problem: null });
  app.account = { ...newAccount(`@${username}:${server}`), recovery };
  publish();
}

async function start() {
  (video.srcObject as MediaStream | null)?.getTracks().forEach((track) => track.stop());
  video.srcObject = await navigator.mediaDevices.getUserMedia({
    video: { facingMode: front ? "user" : "environment", width: 1920, height: 1080 },
  });
  await video.play();
  video.style.transform = front ? "scaleX(-1)" : "";
  ready.forEach((listener) => listener());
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
      const shot = document.createElement("canvas");
      freeze(shot);
      still.width = shot.width;
      still.height = shot.height;
      still.getContext("2d")!.drawImage(shot, 0, 0);
      still.hidden = false;
      const id = nextShot++;
      shots.set(id, shot);
      return { id };
    },
    live: async () => void (still.hidden = true),
    discard: async (id) => {
      shots.delete(id);
      still.hidden = true;
    },
    onReady: (listener) => on(ready, listener),
  },
  state: {
    current: async () => structuredClone(app),
    onChange: (listener) => on(changed, listener),
    restore: async () => {},
    networkChanged: async () => {},
  },
  signIn: {
    find: async (typed) => {
      await soon();
      const [, username, name] = /^(?:@?([^@:/]+)[:@])?(?:https:\/\/)?([^/]+)\/?$/.exec(typed.trim().toLowerCase()) ?? [];
      const known = SERVERS[name ?? ""] ?? fail("There’s no Matrix server at that address.");
      server = name!;
      return { name: server, username: username ?? null, oauth: false, canRegister: false, password: false, providers: [], ...known };
    },
    password: async (username, password) => {
      await soon();
      if (password !== "secret") fail("Wrong username or password.");
      signIn(username, "locked");
    },
    browser: async (how) => {
      await soon();
      if (server === "closed.example.org" && how.kind === "oauth" && !how.clientId) {
        fail("That server only accepts apps it already knows. Ask its owner for a client ID.", true);
      }
      app.inBrowser = true;
      app.problem = null;
      publish();
      // Tests play the part of the browser.
      addEventListener("signed-in-elsewhere", () => app.inBrowser && signIn("new", "missing"), { once: true });
    },
    cancel: async () => {
      app.inBrowser = false;
      publish();
    },
  },
  account: {
    signOut: async () => {
      Object.assign(app, { phase: "signedOut", account: null });
      publish();
    },
    createRecoveryKey: async () => {
      await soon();
      account().recovery = "ready";
      publish();
      return "EsTb Aq9d kW3x 7hPv mN2c Rz8f Yt6g Jq4s Lb5n Xw1k Ue7r Do3a";
    },
    useRecoveryKey: async (key) => {
      await soon();
      if (key.trim() !== "right") fail("That recovery key doesn’t match. Check it and try again.");
      account().recovery = "ready";
      publish();
    },
  },
  photos: {
    send: async (photo) => {
      const url = await compose(photo);
      for (const id of photo.to) {
        const to = find(id)!;
        const photoId = `$${nextPhoto++}`;
        urls.set(photoId, url);
        to.activity = { kind: "sent", at: Date.now(), reason: null };
        to.waiting.push({ id: photoId, seconds: photo.seconds, at: Date.now(), ready: true });
      }
      publish();
    },
    retry: async (to) => {
      find(to)!.activity = { kind: "sending", at: Date.now(), reason: null };
      publish();
    },
    discardFailed: async (to) => {
      find(to)!.activity = null;
      publish();
    },
    url: (id) => urls.get(id) ?? "",
    reveal: async (id) => {
      for (const from of account().friends) {
        const index = from.waiting.findIndex((w) => w.id === id);
        if (index < 0) continue;
        from.waiting.splice(index, 1);
        publish();
        return true;
      }
      return false;
    },
    close: async (id) => void urls.delete(id),
  },
  friends: {
    find: async (typed) => {
      await soon();
      const known = ["Alex", "Robin", "Jamie", "Jo"].map((name) => ({ id: friend(name).id, name }));
      if (/^@.+:.+/.test(typed)) return known.filter((p) => p.id === typed);
      return known.filter((p) => p.name.toLowerCase().startsWith(typed.toLowerCase()));
    },
    add: async (id) => {
      await soon();
      account().friends.push(friend(id[1]!.toUpperCase() + id.slice(2, id.indexOf(":")), { accepted: false }));
      publish();
    },
    remove: async (id) => {
      account().friends = account().friends.filter((f) => f.id !== id);
      publish();
    },
    accept: async (room) => {
      const me = account();
      const invite = me.invites.find((i) => i.room === room)!;
      me.friends.unshift(friend(invite.name));
      me.invites = me.invites.filter((i) => i.room !== room);
      publish();
    },
    decline: async (room) => {
      account().invites = account().invites.filter((i) => i.room !== room);
      publish();
    },
  },
  notifications: {
    state: async () => notifications,
    turnOn: async () => (notifications = "on"),
    turnOff: async () => (notifications = "off"),
    onOpened: (listener) => {
      // Tests do the tapping.
      const tapped = (event: Event) => listener((event as CustomEvent<string>).detail);
      addEventListener("notification-tapped", tapped);
      return () => removeEventListener("notification-tapped", tapped);
    },
  },
  insets: { current: async () => ({ top: 0, bottom: 0, keyboard: 0 }), onChange: () => () => {} },
  about: async () => ({ name: "View Once", version: "0.0.0" }),
  share: async () => {},
  copy: async () => {},
  openAppSettings: async () => {},
  leave: async () => {},
};
