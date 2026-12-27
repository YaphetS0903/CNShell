import { Channel, invoke, Resource } from "@tauri-apps/api/core";

export type UpdateNetwork =
  { mode: "system" | "direct" } | { mode: "http" | "socks"; port: number };

export interface DownloadProgress {
  received: number;
  total: number | null;
  attempt: number;
  source: string;
  phase: "connecting" | "downloading" | "retrying" | "verifying";
}

interface Metadata {
  rid: number;
  version: string;
  currentVersion: string;
  body: string | null;
}

export interface Candidate extends Omit<Metadata, "rid"> {
  download: (notify: (progress: DownloadProgress) => void) => Promise<void>;
  install: () => Promise<void>;
  close: () => Promise<void>;
}

export async function check(
  network: UpdateNetwork,
): Promise<{ route: string; update: Candidate | null }> {
  const { route, update } = await invoke<{
    route: string;
    update: Metadata | null;
  }>("update_check", { network });
  if (!update) return { route, update: null };
  const { rid, ...info } = update;
  const handle = new Resource(rid);
  return {
    route,
    update: {
      ...info,
      download(notify) {
        const onProgress = new Channel<DownloadProgress>();
        onProgress.onmessage = notify;
        return invoke<void>("update_download", { rid, onProgress });
      },
      install: () => invoke<void>("update_install", { rid }),
      close: () => handle.close(),
    },
  };
}
