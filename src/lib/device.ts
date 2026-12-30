import type { RenderedCaption } from "./caption";

export interface CameraState {
  allowed: boolean;
  streaming: boolean;
  front: boolean;
  canFlip: boolean;
  coldStartMs?: number | null;
}

export interface Shot {
  id: number;
  /** Time spent freezing the frame, for the timing overlay. */
  frozenMs: number;
}

export interface Insets {
  top: number;
  bottom: number;
  keyboard: number;
}

export interface SnapSummary {
  id: string;
  from: string;
  seconds: number;
  opened: boolean;
}

export interface Outgoing {
  shot: number;
  caption: RenderedCaption | null;
  to: string[];
  seconds: number;
}

export type Permission = "granted" | "denied" | "ask";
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
    onReady(listener: (coldStartMs: number) => void): Stop;
  };
  snaps: {
    send(snap: Outgoing): Promise<void>;
    inbox(): Promise<SnapSummary[]>;
    photoUrl(id: string): string;
    /** Marks a snap as opened. False means it must not be shown. */
    reveal(id: string): Promise<boolean>;
    burn(id: string): Promise<void>;
    onChange(listener: () => void): Stop;
  };
  insets: {
    current(): Promise<Insets>;
    onChange(listener: (insets: Insets) => void): Stop;
  };
  appName(): Promise<string>;
  openAppSettings(): Promise<void>;
  /** Goes to the background, as the back gesture does on a home screen. */
  leave(): Promise<void>;
  diagnostics: {
    https(server: string): Promise<string>;
    storage(): Promise<boolean>;
    returnLink(): Promise<string>;
    onReturn(listener: () => void): Stop;
  };
}

export const device: Device =
  "__TAURI_INTERNALS__" in window ? (await import("./device.native")).native : (await import("./device.browser")).browser;
