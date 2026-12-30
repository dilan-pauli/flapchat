import { graphemes } from "./caption";
import type { AccountState, Friend } from "./device";

export function ago(at: number, now = Date.now()): string {
  const minutes = Math.floor((now - at) / 60_000);
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min ago`;
  if (minutes < 24 * 60) return `${Math.floor(minutes / 60)} h ago`;
  return `${Math.floor(minutes / (24 * 60))} d ago`;
}

export const initial = (name: string) => (graphemes(name.trim())[0] ?? "?").toUpperCase();

/** What's going on with someone, in a few words. */
export function status(friend: Friend, connection: AccountState["connection"]): string {
  const { waiting, activity, accepted } = friend;
  if (waiting.length) {
    if (!waiting[0]!.ready) return connection === "offline" ? "New photo, once you’re online" : "Downloading a photo…";
    return waiting.length > 1 ? `${waiting.length} new photos` : "New photo";
  }
  switch (activity?.kind) {
    case "failed":
      return "Couldn’t send";
    case "sending":
      return connection === "offline" ? "Sends once you’re online" : "Sending…";
    case "sent":
      return accepted ? `Sent ${ago(activity.at)}` : "Sent. They haven’t accepted yet";
    case "opened":
      return `Opened ${ago(activity.at)}`;
    default:
      return accepted ? "No photos yet" : "Hasn’t accepted yet";
  }
}
