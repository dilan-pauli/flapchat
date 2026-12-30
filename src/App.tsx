import { useEffect, useState } from "react";
import { useAppState } from "./hooks/useAppState";
import { useKeyboard } from "./hooks/useInsets";
import { device, type Permission } from "./lib/device";
import { settings } from "./lib/settings";
import { AllowCamera } from "./screens/AllowCamera";
import { Home } from "./screens/Home";
import { Recovery } from "./screens/Recovery";
import { Stuck } from "./screens/Stuck";
import { Welcome } from "./screens/Welcome";

/** One thing at a time on first launch, and straight to the camera on every other. */
export function App() {
  const keyboard = useKeyboard();
  const state = useAppState();
  const [permission, setPermission] = useState<Permission | null>(null);
  const [recoveryAsked, setRecoveryAsked] = useState(() => settings.get().recoveryAsked);

  useEffect(() => void device.camera.permission().then(setPermission), []);

  const { phase, account } = state;
  if (phase === "signedOut") return <Welcome state={state} />;
  if (phase === "stuck") return <Stuck problem={state.problem} />;
  if (permission === null || (phase === "starting" && !settings.get().signedIn)) return null;
  if (account && !account.expired && recoveryAsked !== account.id) {
    return (
      <Recovery
        account={account}
        onDone={() => {
          settings.set({ recoveryAsked: account.id });
          setRecoveryAsked(account.id);
        }}
      />
    );
  }
  if (permission !== "granted") {
    return <AllowCamera denied={permission === "denied"} onAllow={async () => setPermission(await device.camera.requestPermission())} />;
  }
  return <Home account={account} keyboard={keyboard} />;
}
