import { addPluginListener, convertFileSrc, invoke, type PluginListener } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { CameraState, Device, Insets, Permission, Shot } from "./device";

const camera = <T>(command: string, args?: Record<string, unknown>) => invoke<T>(`plugin:native-camera|${command}`, args);
const platform = <T>(command: string) => invoke<T>(`plugin:native-platform|${command}`);

/** Listeners register asynchronously. This makes stopping one safe at any moment. */
function subscribe(pending: Promise<PluginListener | (() => void)>): () => void {
  return () => void pending.then((l) => (typeof l === "function" ? l() : l.unregister()));
}

const toPermission = ({ camera }: { camera: string }): Permission =>
  camera === "granted" ? "granted" : camera === "denied" ? "denied" : "ask";

export const native: Device = {
  native: true,
  camera: {
    state: () => camera<CameraState>("state"),
    permission: async () => toPermission(await camera("check_permissions")),
    requestPermission: async () => toPermission(await camera("request_permissions", { permissions: ["camera"] })),
    start: () => camera<CameraState>("start", {}),
    flip: () => camera<CameraState>("flip"),
    shoot: () => camera<Shot>("shoot"),
    live: () => camera("live"),
    discard: (id) => camera("discard", { id }),
    onReady: (listener) =>
      subscribe(addPluginListener("native-camera", "ready", (e: { coldStartMs: number }) => listener(e.coldStartMs))),
  },
  snaps: {
    send: (snap) => invoke("send_snap", { ...snap }),
    inbox: () => invoke("inbox"),
    photoUrl: (id) => convertFileSrc(id, "snap"),
    reveal: (id) => invoke("reveal", { id }),
    burn: (id) => invoke("burn", { id }),
    onChange: (listener) => subscribe(listen("inbox-changed", listener)),
  },
  insets: {
    current: () => platform<Insets>("insets"),
    onChange: (listener) => subscribe(addPluginListener("native-platform", "insets", listener)),
  },
  appName: async () => (await invoke<{ name: string }>("identity")).name,
  openAppSettings: () => platform("open_app_settings"),
  leave: () => platform("leave"),
  diagnostics: {
    https: (server) => invoke("check_https", { server }),
    storage: () => invoke("check_storage"),
    returnLink: () => invoke("check_return_link"),
    onReturn: (listener) => subscribe(listen("returned", listener)),
  },
};
