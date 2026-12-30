import { device } from "../lib/device";

export function AllowCamera({ denied, onAllow }: { denied: boolean; onAllow(): void }) {
  return (
    <section className="screen ask" aria-label="Camera access">
      <h1>One last thing</h1>
      <p className="muted">
        {denied
          ? "Camera access is switched off. Turn it on in your phone’s settings to take photos."
          : "The app opens straight to your camera, so it needs access. Photos stay on this phone until you send them."}
      </p>
      <button className="primary wide" onClick={denied ? () => void device.openAppSettings() : onAllow}>
        {denied ? "Open settings" : "Allow camera"}
      </button>
      {denied && <button className="quiet" onClick={onAllow}>Try again</button>}
    </section>
  );
}
