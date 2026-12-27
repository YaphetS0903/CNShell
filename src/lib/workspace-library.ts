import { validDirectory } from "../features/files/places";
import type { WorkspaceSnapshot } from "./workspace-persistence";
import { validateLayout } from "../features/terminal/terminal-layout";

export type SavedWorkspace = {
  name: string;
  versions: { at: number; snapshot: WorkspaceSnapshot }[];
};
export function readLibrary(data: unknown): SavedWorkspace[] {
  if (data === null) return [];
  const invalid = new Error("工作区数据异常，已停止写入以保留原记录");
  if (!Array.isArray(data) || data.length > 30) throw invalid;
  const names = new Set<string>();
  for (const item of data as SavedWorkspace[]) {
    if (
      typeof item?.name !== "string" ||
      !item.name.trim() ||
      names.has(item.name) ||
      !Array.isArray(item.versions) ||
      !item.versions.length ||
      item.versions.length > 5
    )
      throw invalid;
    names.add(item.name);
    for (const version of item.versions) {
      const s = version?.snapshot;
      if (
        !Number.isFinite(version?.at) ||
        !Array.isArray(s?.sessions) ||
        !s.sessions.length ||
        !s.sessions.every(
          (e) =>
            typeof e?.id === "string" &&
            typeof e.connectionId === "string" &&
            [e.cwd, e.filePath].every(
              (p) =>
                p == null ||
                (p === e.filePath &&
                  typeof p === "string" &&
                  p.startsWith("cnshell-raw-path:")) ||validDirectory(p),
            ),
        )
      )
        throw invalid;
      s.terminalLayout = validateLayout(
        s.terminalLayout,
        new Set(s.sessions.map((e) => e.id)),
      );
    }
  }
  return data;
}
export function saveVersion(
  items: SavedWorkspace[],
  name: string,
  snapshot: WorkspaceSnapshot,
  previous?: string,
) {
  name = name.trim();
  if (!name || name.length > 48) throw Error("请填写 1 到 48 个字符的名称");
  if (!snapshot.sessions.length) throw Error("请先打开 SSH 或 Mosh 会话");
  if (items.some((i) => i.name === name && name !== previous))
    throw Error("名称已存在");
  const versions = items.find((i) => i.name === previous)?.versions ?? [];
  return readLibrary([
    { name, versions: [{ at: Date.now(), snapshot }, ...versions].slice(0, 5) },
    ...items.filter((i) => i.name !== previous),
  ]);
}
