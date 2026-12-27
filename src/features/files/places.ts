const key = (id: string) => "cnshell-places-v1:" + id;
type Places = { recent: string[]; stars: string[]; follow: boolean };
export function validDirectory(path: unknown): path is string {
  return (
    typeof path === "string" &&
    path.startsWith("/") &&
    path.length <= 16384 &&
    !Array.from(path).some(
      (c) => c.charCodeAt(0) < 32 || c.charCodeAt(0) === 127,
    )
  );
}
export function readPlaces(id: string): Places {
  const empty = { recent: [], stars: [], follow: false };
  try {
    const raw = JSON.parse(localStorage.getItem(key(id)) ?? "{}");
    return {
      recent: raw.recent?.filter(validDirectory).slice(0, 20) ?? [],
      stars: raw.stars?.filter(validDirectory).slice(0, 50) ?? [],
      follow: raw.follow === true,
    };
  } catch {
    return empty;
  }
}
export function writePlaces(id: string, patch: Partial<Places>) {
  const value = { ...readPlaces(id), ...patch };
  localStorage.setItem(key(id), JSON.stringify(value));
  return value;
}
export function recordDirectory(id: string, path: string) {
  if (!validDirectory(path)) return;
  const { recent } = readPlaces(id);
  if (recent[0] === path) return;
  try {
    writePlaces(id, {
      recent: [path, ...recent.filter((p) => p !== path)].slice(0, 20),
    });
  } catch {
    /* Never block listing if local storage is full. */
  }
}
