import { useEffect, useState } from "react";
import { device, type AppState } from "../lib/device";
import { settings } from "../lib/settings";

const STARTING: AppState = { phase: "starting", inBrowser: false, problem: null, account: null };

/** Everything that doesn't come from the camera, as Rust last described it. */
export function useAppState(): AppState {
  const [state, setState] = useState(STARTING);

  useEffect(() => {
    let heard = false;
    const show = (next: AppState) => {
      if (next.phase === "signedIn") settings.set({ signedIn: true });
      if (next.phase === "signedOut") settings.set({ signedIn: false, recoveryAsked: null });
      setState(next);
    };
    const stop = device.state.onChange((next) => {
      heard = true;
      show(next);
    });
    // Anything heard in the meantime is newer than this answer.
    void device.state.current().then((next) => heard || show(next));

    const awake = () => void device.state.setAwake(!document.hidden);
    const online = () => void device.state.networkChanged();
    document.addEventListener("visibilitychange", awake);
    addEventListener("online", online);
    return () => {
      stop();
      document.removeEventListener("visibilitychange", awake);
      removeEventListener("online", online);
    };
  }, []);

  return state;
}
