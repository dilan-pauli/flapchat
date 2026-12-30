import { useCallback, useEffect, useRef, useState } from "react";
import { device, type SnapSummary } from "../lib/device";

/** Unopened snaps, each with its photo already decoded and waiting. */
export function useInbox() {
  const [snaps, setSnaps] = useState<SnapSummary[]>([]);
  const photos = useRef(new Map<string, HTMLImageElement>());

  useEffect(() => {
    const refresh = async () => {
      const inbox = await device.snaps.inbox();
      for (const { id } of inbox) {
        if (photos.current.has(id)) continue;
        const photo = new Image();
        photo.src = device.snaps.photoUrl(id);
        photos.current.set(id, photo);
        // A failure shows up when it's opened. Decoding early is only to save time.
        photo.decode().catch(() => {});
      }
      setSnaps(inbox);
    };
    void refresh();
    return device.snaps.onChange(refresh);
  }, []);

  /** The photo, or null if this snap was already opened. Never returns the same one twice. */
  const open = useCallback(async (id: string) => {
    const photo = photos.current.get(id);
    if (!photo || !(await device.snaps.reveal(id))) return null;
    return photo;
  }, []);

  const burn = useCallback((id: string) => {
    photos.current.delete(id);
    setSnaps((s) => s.filter((snap) => snap.id !== id));
    void device.snaps.burn(id);
  }, []);

  return { snaps, open, burn };
}
