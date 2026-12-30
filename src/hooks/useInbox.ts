import { useCallback, useEffect, useRef, useState } from "react";
import { device, type SnapSummary } from "../lib/device";

interface Ready {
  photo: HTMLImageElement;
  decoded: Promise<void>;
}

function load(id: string): Ready {
  const photo = new Image();
  // Drawn in the same frame as the screen around it, never a moment later.
  photo.decoding = "sync";
  photo.src = device.snaps.photoUrl(id);
  const decoded = photo.decode();
  // Decoding early only saves time. If it failed, that matters once the snap is opened.
  decoded.catch(() => {});
  return { photo, decoded };
}

/** Unopened snaps, each with its photo already decoded and waiting. */
export function useInbox() {
  const [snaps, setSnaps] = useState<SnapSummary[]>([]);
  const photos = useRef(new Map<string, Ready>());

  useEffect(() => {
    const refresh = async () => {
      const inbox = await device.snaps.inbox();
      for (const { id } of inbox) {
        if (!photos.current.has(id)) photos.current.set(id, load(id));
      }
      setSnaps(inbox);
    };
    void refresh();
    return device.snaps.onChange(refresh);
  }, []);

  /**
   * The photo, or null if this snap was already opened. Never returns the same one twice.
   * Rejects if the photo can't be shown, and then the snap stays unopened: it only counts as
   * seen once there is something to see.
   */
  const open = useCallback(async (id: string) => {
    const ready = photos.current.get(id);
    if (!ready) return null;
    try {
      await ready.decoded;
    } catch (error) {
      photos.current.set(id, load(id));
      throw error;
    }
    return (await device.snaps.reveal(id)) ? ready.photo : null;
  }, []);

  const burn = useCallback((id: string) => {
    photos.current.delete(id);
    setSnaps((s) => s.filter((snap) => snap.id !== id));
    void device.snaps.burn(id);
  }, []);

  return { snaps, open, burn };
}
