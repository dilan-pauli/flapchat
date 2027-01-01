/** Choices that belong to this phone rather than to the account. */
export interface Settings {
  /** How long photos can be seen for, unless changed for one photo. */
  seconds: number;
  /** The account that has been through recovery, or put it off. */
  recoveryAsked: string | null;
  /** Someone was signed in last time, so the camera can be shown before that has been confirmed. */
  signedIn: boolean;
  /** Notifications have been offered. Android only lets an app ask a few times. */
  notificationsAsked: boolean;
}

export const TIMES = [3, 5, 10];
const KEY = "settings";
const DEFAULTS: Settings = { seconds: 5, recoveryAsked: null, signedIn: false, notificationsAsked: false };

function read(): Settings {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
  } catch {
    return DEFAULTS;
  }
}

let current = read();

export const settings = {
  get: () => current,
  set(change: Partial<Settings>) {
    current = { ...current, ...change };
    localStorage.setItem(KEY, JSON.stringify(current));
  },
};
