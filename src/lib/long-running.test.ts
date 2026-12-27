import { afterEach, expect, it, vi } from "vitest";
import { api } from "./api";
import {
  appendMonitorHistory,
  appendMonitorSample,
  type MonitorHistorySample,
} from "./runtime-metrics";
import { collect, sampleGroup } from "../features/monitor/polling";
import { createWorkspaceSnapshot } from "./workspace-persistence";
import { saveVersion, readLibrary } from "./workspace-library";
import {
  recordDirectory,
  readPlaces,
  writePlaces,
} from "../features/files/places";
import { useAppStore } from "../store/app-store";
import type { TransferTask } from "../types";

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  useAppStore.getState().setTransfers([]);
});
const capture = (cwd: string) =>
  createWorkspaceSnapshot(
    [
      {
        id: "s",
        connectionId: "server",
        sessionType: "terminal",
        status: "online",
        title: "host",
        startedAt: "",
        lastError: null,
        pinned: true,
      },
    ],
    "s",
    new Map([["s", cwd]]),
    {
      bottomHeight: 260,
      bottomOpen: true,
      connectionsOpen: true,
      monitorOpen: false,
      connectionWidth: 300,
      monitorWidth: 210,
      terminalLayout: { type: "leaf", sessionId: "s" },
    },
    new Map([["s", { path: "/var" }]]),
  );
it("keeps five independent workspace versions and rejects broken or duplicate saves", () => {
  let items = saveVersion([], "one", capture("/"));
  for (let i = 1; i <= 9; i++)
    items = saveVersion(items, "one", capture("/" + i), "one");
  const versions = readLibrary(JSON.parse(JSON.stringify(items)))[0].versions;
  expect(versions).toHaveLength(5);
  expect(versions[4].snapshot.sessions[0]).toMatchObject({
    pinned: true,
    cwd: "/5",
    filePath: "/var",
  });
  expect(() => saveVersion(items, " one ", capture("/"))).toThrow();
  expect(() => readLibrary([{ name: "broken", versions: [] }])).toThrow();
  expect(() => saveVersion([], "two", capture("/a\nb"))).toThrow();
});
it("isolates favorites by connection and only retains 20 unique recent directories", () => {
  writePlaces("a", { stars: ["/1"] });
  for (let i = 0; i < 50; i++) recordDirectory("a", "/" + i);
  recordDirectory("a", "/46");
  recordDirectory("a", "/bad\nname");
  expect(readPlaces("a").recent[0]).toBe("/46");
  expect(new Set(readPlaces("a").recent).size).toBe(20);
  expect(readPlaces("a").stars).toEqual(["/1"]);
  expect(readPlaces("b").recent).toEqual([]);
});
it("keeps a bounded history over 24 hours of one-second samples including edge intervals", () => {
  let history: MonitorHistorySample[] = [];
  for (let t = 0; t < 86400; t++)
    history = appendMonitorHistory(
      history,
      {
        timestamp: t * 1000,
        cpu: t % 100,
        received: 0,
        sent: 0,
        latency: null,
      },
      1000,
    );
  expect(history.length).toBe(300);
  expect(history[0].timestamp).toBe(86100000);
  for (const interval of [0, NaN, 300000, 600000])
    expect(appendMonitorSample([1, 2], 3, interval)).toEqual([3]);
  expect(appendMonitorSample(Array(2000).fill(0), 3, 1)).toHaveLength(600);
});
it("deduplicates pending requests, releases failed ones and never exceeds two workers per sweep", async () => {
  const apiCall = vi
    .spyOn(api, "monitorSnapshot")
    .mockRejectedValue(new Error("offline"));
  const p = collect("s");
  expect(collect("s")).toBe(p);
  await expect(p).rejects.toThrow();
  await expect(collect("s")).rejects.toThrow();
  expect(apiCall).toHaveBeenCalledTimes(2);
  let running = 0,
    peak = 0,
    seen = 0;
  await sampleGroup(
    Array.from({ length: 500 }, (_, i) => String(i)),
    () => true,
    async () => {
      running++;
      peak = Math.max(peak, running);
      seen++;
      await Promise.resolve();
      running--;
    },
  );
  expect([peak, seen]).toEqual([2, 500]);
});
it("a retry replaces its old failed record without overwriting newer progress", () => {
  const old = {
    id: "a",
    status: "failed",
    createdAt: "old",
    transferredBytes: 50,
    totalBytes: 80,
  } as TransferTask;
  const next = { ...old, createdAt: "new", status: "queued" } as TransferTask;
  const store = useAppStore.getState();
  store.setTransfers([old]);
  store.addTransfer(next);
  expect(useAppStore.getState().transfers[0].status).toBe("queued");
  store.upsertTransfer({ ...next, status: "running", transferredBytes: 70 });
  store.addTransfer(next);
  expect(useAppStore.getState().transfers[0].transferredBytes).toBe(70);
  store.setTransfers([]);
  expect(useAppStore.getState().transferMetrics).toEqual({});
});
