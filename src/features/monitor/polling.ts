import { useState, useEffect } from "react";
import { api } from "../../lib/api";
import type { MonitorSnapshot } from "../../types";

export function useVisible() {
  const [visible, set] = useState(() => !document.hidden);
  useEffect(() => {
    const changed = () => set(!document.hidden);
    document.addEventListener("visibilitychange", changed);
    return () => document.removeEventListener("visibilitychange", changed);
  }, []);
  return visible;
}
const pending = new Map<string, Promise<MonitorSnapshot>>();
export function collect(id: string): Promise<MonitorSnapshot> {
  const running = pending.get(id);
  if (running) return running;
  const promise = api.monitorSnapshot(id).finally(() => pending.delete(id));
  pending.set(id, promise);
  return promise;
}
export async function sampleGroup(
  ids: string[],
  alive: () => boolean,
  read: (id: string) => Promise<void>,
) {
  let index = 0;
  async function worker() {
    while (alive() && index < ids.length) {
      await read(ids[index++]);
    }
  }
  await Promise.all([worker(), worker()]);
}
