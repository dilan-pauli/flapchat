import type { RenderedCaption } from "./caption";

export interface CameraState {
  allowed: boolean;
  streaming: boolean;
  front: boolean;
  canFlip: boolean;
}

export interface Shot {
  id: number;
}

export interface Insets {
  top: number;
  bottom: number;
  keyboard: number;
}

export interface Outgoing {
  shot: number;
  caption: RenderedCaption | null;
  to: string[];
  seconds: number;
}

/** A photo that hasn't been opened. */
export interface Waiting {
  id: string;
  seconds: number;
  at: number;
  /** Downloaded and decrypted, so opening it won't have to wait. */
  ready: boolean;
}

/** The latest photo sent to someone. */
export interface Activity {
  kind: "sending" | "failed" | "sent" | "opened";
  at: number;
  reason: string | null;
}

export interface Friend {
  id: string;
  name: string;
  accepted: boolean;
  /** Oldest first. */
  waiting: Waiting[];
  activity: Activity | null;
}

export interface Invite {
  room: string;
  from: string;
  name: string;
}

export interface Person {
  id: string;
  name: string;
}

export interface AccountState {
  id: string;
  server: string;
  connection: "connecting" | "online" | "offline";
  /** False until the server has told us who our friends are for the first time. */
  synced: boolean;
  /** The server ended this session. */
  expired: boolean;
  recovery: "unknown" | "missing" | "locked" | "ready";
  /** The server knows how to reach this phone while the app is closed. */
  reachable: boolean;
  /** Most recent first. */
  friends: Friend[];
  invites: Invite[];
}

export interface AppState {
  phase: "starting" | "signedOut" | "signedIn" | "stuck";
  /** Someone is signing in on their server's page. */
  inBrowser: boolean;
  problem: string | null;
  account: AccountState | null;
}

export interface ServerInfo {
  name: string;
  username: string | null;
  oauth: boolean;
  canRegister: boolean;
  password: boolean;
  providers: { id: string; name: string }[];
}

export type BrowserSignIn = { kind: "oauth"; register?: boolean; clientId?: string } | { kind: "provider"; id: string };

/** How everything here fails: with a sentence that's ready to show. */
export interface Failure {
  message: string;
  needsClientId: boolean;
}

export const isFailure = (error: unknown): error is Failure =>
  typeof error === "object" && error !== null && "needsClientId" in error;
export const explain = (error: unknown) => (isFailure(error) ? error.message : "Something went wrong. Please try again.");

export type Permission = "granted" | "denied" | "ask";
/**
 * `ask` and `blocked` both lack Android's permission, but only `ask` can still be answered from
 * here. `unavailable` is a phone with no push service, which is how messages reach a closed app.
 */
export type Notifications = "on" | "off" | "ask" | "blocked" | "unavailable";
type Stop = () => void;

/**
 * Everything the interface needs from the machine it runs on. Phones use the native camera and
 * Rust. A plain browser gets a stand-in, so the whole interface can be worked on and tested there.
 */
export interface Device {
  native: boolean;
  camera: {
    state(): Promise<CameraState>;
    permission(): Promise<Permission>;
    requestPermission(): Promise<Permission>;
    start(): Promise<CameraState>;
    flip(): Promise<CameraState>;
    /** Freezes the picture on screen, then keeps improving it in the background. */
    shoot(): Promise<Shot>;
    /** Returns to the live picture, leaving the shot available to send. */
    live(): Promise<void>;
    discard(id: number): Promise<void>;
    onReady(listener: () => void): Stop;
  };
  state: {
    current(): Promise<AppState>;
    onChange(listener: (state: AppState) => void): Stop;
    /** Tries again to open an account that wouldn't. */
    restore(): Promise<void>;
    networkChanged(): Promise<void>;
  };
  signIn: {
    find(typed: string): Promise<ServerInfo>;
    password(username: string, password: string): Promise<void>;
    /** Opens the server's page. The state changes once someone comes back from it. */
    browser(how: BrowserSignIn): Promise<void>;
    cancel(): Promise<void>;
  };
  account: {
    signOut(): Promise<void>;
    createRecoveryKey(): Promise<string>;
    useRecoveryKey(key: string): Promise<void>;
  };
  photos: {
    send(photo: Outgoing): Promise<void>;
    retry(to: string): Promise<void>;
    discardFailed(to: string): Promise<void>;
    url(id: string): string;
    /** Uses a photo up. False means it must not be shown. */
    reveal(id: string): Promise<boolean>;
    close(id: string): Promise<void>;
  };
  friends: {
    find(typed: string): Promise<Person[]>;
    add(id: string): Promise<void>;
    remove(id: string, block: boolean): Promise<void>;
    accept(room: string): Promise<void>;
    decline(room: string, block: boolean): Promise<void>;
  };
  notifications: {
    /** If they're on, this also keeps them working. Call it each time the app starts. */
    state(): Promise<Notifications>;
    turnOn(): Promise<Notifications>;
    turnOff(): Promise<Notifications>;
    /** Someone tapped a notification about this person. */
    onOpened(listener: (id: string) => void): Stop;
  };
  insets: {
    current(): Promise<Insets>;
    onChange(listener: (insets: Insets) => void): Stop;
  };
  about(): Promise<{ name: string; version: string }>;
  share(text: string): Promise<void>;
  copy(text: string): Promise<void>;
  openAppSettings(): Promise<void>;
  /** Goes to the background, as the back gesture does on a home screen. */
  leave(): Promise<void>;
}

export const device: Device =
  "__TAURI_INTERNALS__" in window ? (await import("./device.native")).native : (await import("./device.browser")).browser;
