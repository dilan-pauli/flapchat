import { addPluginListener, convertFileSrc, invoke, type PluginListener } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { AppState, CameraState, Device, Insets, Notifications, Permission, Shot } from "./device";

const camera = <T>(command: string, args?: Record<string, unknown>) => invoke<T>(`plugin:native-camera|${command}`, args);
const platform = <T>(command: string, args?: Record<string, unknown>) => invoke<T>(`plugin:native-platform|${command}`, args);

/** Listeners register asynchronously. This makes stopping one safe at any moment. */
function subscribe(pending: Promise<PluginListener | (() => void)>): () => void {
  return () => void pending.then((l) => (typeof l === "function" ? l() : l.unregister()));
}

const notifications = async (command: string) => (await platform<{ state: Notifications }>(command)).state;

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
    onReady: (listener) => subscribe(addPluginListener("native-camera", "ready", listener)),
  },
  state: {
    current: () => invoke("state"),
    onChange: (listener) => subscribe(listen<AppState>("state", (event) => listener(event.payload))),
    restore: () => invoke("restore"),
    networkChanged: () => invoke("network_changed"),
  },
  signIn: {
    find: (typed) => invoke("find_server", { typed }),
    password: (username, password) => invoke("sign_in", { username, password }),
    browser: (how) => invoke("sign_in_with_browser", { how }),
    cancel: () => invoke("cancel_sign_in"),
  },
  account: {
    signOut: () => invoke("sign_out"),
    createRecoveryKey: () => invoke("create_recovery_key"),
    useRecoveryKey: (key) => invoke("use_recovery_key", { key }),
  },
  photos: {
    send: (photo) => invoke("send_photo", { ...photo }),
    retry: (to) => invoke("retry", { to }),
    discardFailed: (to) => invoke("discard_failed", { to }),
    url: (id) => convertFileSrc(id, "snap"),
    reveal: (id) => invoke("reveal", { id }),
    close: (id) => invoke("close", { id }),
  },
  friends: {
    find: (typed) => invoke("find_people", { typed }),
    add: (id) => invoke("add_friend", { id }),
    remove: (id, block) => invoke("remove_friend", { id, block }),
    accept: (room) => invoke("accept_invite", { room }),
    decline: (room, block) => invoke("decline_invite", { room, block }),
  },
  notifications: {
    state: () => notifications("notifications"),
    turnOn: () => notifications("turn_on_notifications"),
    turnOff: () => notifications("turn_off_notifications"),
    onOpened: (listener) => {
      const take = () => void platform<{ about?: string }>("take_opened").then(({ about }) => about && listener(about));
      const listening = addPluginListener("native-platform", "opened", take);
      // The tap may be what started the app, long before this page was listening.
      void listening.then(take);
      return subscribe(listening);
    },
  },
  insets: {
    current: () => platform<Insets>("insets"),
    onChange: (listener) => subscribe(addPluginListener("native-platform", "insets", listener)),
  },
  about: () => invoke("about"),
  share: (text) => platform("share", { text }),
  copy: (text) => platform("copy", { text }),
  openAppSettings: () => platform("open_app_settings"),
  leave: () => platform("leave"),
};
