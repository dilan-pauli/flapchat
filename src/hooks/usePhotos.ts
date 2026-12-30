import { useCallback, useEffect, useRef } from "react";
import { device, type Friend, type Waiting } from "../lib/device";

/** A decoded photo takes about 8 MB, so only the ones that could be opened next are kept. */
const DECODED = 8;

interface Ready {
  image: HTMLImageElement;
  decoded: Promise<void>;
}

function load(id: string): Ready {
  const image = new Image();
  // Drawn in the same frame as the screen around it, never a moment later.
  image.decoding = "sync";
  image.src = device.photos.url(id);
  const decoded = image.decode();
  // Decoding early only saves time. If it failed, that matters once the photo is opened.
  decoded.catch(() => {});
  return { image, decoded };
}

/** Keeps each friend's next photo decoded, so that opening it only means putting it on screen. */
export function usePhotos(friends: Friend[]) {
  const photos = useRef(new Map<string, Ready>());
  /** The page hears that a photo is used up a moment after it is. */
  const opened = useRef(new Set<string>());

  const next = useCallback((friend: Friend) => friend.waiting.find((w) => !opened.current.has(w.id)), []);

  useEffect(() => {
    const wanted = friends.map(next).filter((w) => w?.ready).slice(0, DECODED).map((w) => w!.id);
    for (const id of photos.current.keys()) if (!wanted.includes(id)) photos.current.delete(id);
    for (const id of wanted) if (!photos.current.has(id)) photos.current.set(id, load(id));
  }, [friends, next]);

  /**
   * The photo, or null if it was already opened. Never returns the same one twice. Rejects if it
   * can't be shown, and then it stays unopened: it only counts as seen once there is something
   * to see.
   */
  const open = useCallback(async ({ id }: Waiting) => {
    const ready = photos.current.get(id) ?? load(id);
    try {
      await ready.decoded;
    } catch (error) {
      photos.current.delete(id);
      throw error;
    }
    if (!(await device.photos.reveal(id))) return null;
    opened.current.add(id);
    photos.current.delete(id);
    return ready.image;
  }, []);

  return { next, open };
}
