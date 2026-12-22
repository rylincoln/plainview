import { useEffect, useState } from "react";
import type { Player } from "./player";

/** A value read from the player, re-read every frame; renders only when it changes. */
export function usePlayer<T>(player: Player, read: (player: Player) => T): T {
  const [value, setValue] = useState(() => read(player));
  useEffect(() => {
    setValue(read(player));
    return player.subscribe(() => setValue(read(player)));
    // `read` is expected to be a plain reader that does not change.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [player]);
  return value;
}
