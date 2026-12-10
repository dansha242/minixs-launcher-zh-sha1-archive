import test from "node:test";
import assert from "node:assert/strict";

import {
  PLAYABILITY_SITE_URL,
  buildPlayabilityGpuUrl,
  fetchPlayabilityGpusSession,
  formatShortGpuName,
  matchPlayabilityGpu,
  normalizeGpuName,
  resetPlayabilitySessionCacheForTests,
  resolvePlayabilityAction,
  type PlayabilityGpuEntry,
} from "./playability.ts";

const SAMPLE_GPUS: PlayabilityGpuEntry[] = [
  {
    gpu: "NVIDIA GeForce RTX 4060 Ti",
    vram_gb: 8,
    runs: 42,
    avg_fps: 34.8,
    grade: "Playable",
  },
  {
    gpu: "NVIDIA GeForce RTX 4060",
    vram_gb: 8,
    runs: 0,
    avg_fps: 0,
    grade: "Unknown",
  },
  {
    gpu: "AMD Radeon RX 9070 XT",
    vram_gb: 16,
    runs: 310,
    avg_fps: 35.2,
    grade: "Great",
  },
  {
    gpu: "Intel(R) Arc(TM) B580",
    vram_gb: 12,
    runs: 1,
    avg_fps: 28.4,
    grade: "Playable",
  },
];

test("normalizeGpuName and formatShortGpuName strip trademark markers and vendor prefixes", () => {
  assert.equal(normalizeGpuName("NVIDIA GeForce RTX 4060 Ti"), "rtx 4060 ti");
  assert.equal(normalizeGpuName("AMD Radeon(TM) RX 9070 XT"), "rx 9070 xt");
  assert.equal(normalizeGpuName("Intel(R) Arc(TM) B580"), "arc b580");

  assert.equal(formatShortGpuName("NVIDIA GeForce RTX 4060 Ti"), "RTX 4060 Ti");
  assert.equal(formatShortGpuName("AMD Radeon(TM) RX 9070 XT"), "RX 9070 XT");
  assert.equal(formatShortGpuName("Intel(R) Arc(TM) B580"), "Arc B580");
});

test("matchPlayabilityGpu matches across prefixes/suffixes without conflating distinct SKUs", () => {
  const exact = matchPlayabilityGpu("NVIDIA GeForce RTX 4060 Ti", SAMPLE_GPUS);
  assert.equal(exact?.gpu, "NVIDIA GeForce RTX 4060 Ti");

  const strippedPrefix = matchPlayabilityGpu("RTX 4060 Ti", SAMPLE_GPUS);
  assert.equal(strippedPrefix?.gpu, "NVIDIA GeForce RTX 4060 Ti");

  const amdTm = matchPlayabilityGpu("AMD Radeon(TM) RX 9070 XT", SAMPLE_GPUS);
  assert.equal(amdTm?.gpu, "AMD Radeon RX 9070 XT");

  const intelGraphicsSuffix = matchPlayabilityGpu("Intel(R) Arc(TM) B580 Graphics", SAMPLE_GPUS);
  assert.equal(intelGraphicsSuffix?.gpu, "Intel(R) Arc(TM) B580");

  // RTX 4060 has 0 runs and must NOT match RTX 4060 Ti
  assert.equal(matchPlayabilityGpu("NVIDIA GeForce RTX 4060", SAMPLE_GPUS), null);
  assert.equal(matchPlayabilityGpu("NVIDIA GeForce RTX 4060 Laptop GPU", SAMPLE_GPUS), null);
});

test("buildPlayabilityGpuUrl properly URL-encodes the matched GPU name", () => {
  assert.equal(
    buildPlayabilityGpuUrl("NVIDIA GeForce RTX 4060 Ti"),
    "https://playability.minixs.dev/?gpu=NVIDIA%20GeForce%20RTX%204060%20Ti"
  );
  assert.equal(
    buildPlayabilityGpuUrl("AMD Radeon RX 7900 XTX / Custom+Edition"),
    "https://playability.minixs.dev/?gpu=AMD%20Radeon%20RX%207900%20XTX%20%2F%20Custom%2BEdition"
  );
});

test("resolvePlayabilityAction returns matched dual-button model when online and runs >= 1", () => {
  const action = resolvePlayabilityAction("NVIDIA GeForce RTX 4060 Ti", SAMPLE_GPUS);
  assert.equal(action.mode, "matched");
  if (action.mode === "matched") {
    assert.equal(action.primaryLabel, "RTX 4060 Ti Results (42 runs)");
    assert.equal(
      action.primaryUrl,
      "https://playability.minixs.dev/?gpu=NVIDIA%20GeForce%20RTX%204060%20Ti"
    );
    assert.equal(action.secondaryLabel, "All GPUs (playability.minixs.dev)");
    assert.equal(action.secondaryUrl, PLAYABILITY_SITE_URL);
  }

  // Singular run count
  const single = resolvePlayabilityAction("Intel Arc B580 Graphics", SAMPLE_GPUS);
  assert.equal(single.mode, "matched");
  if (single.mode === "matched") {
    assert.equal(single.primaryLabel, "Arc B580 Results (1 run)");
  }
});

test("resolvePlayabilityAction falls back cleanly on 0 runs, unknown GPU, or offline/null", () => {
  const zeroRuns = resolvePlayabilityAction("NVIDIA GeForce RTX 4060", SAMPLE_GPUS);
  assert.deepEqual(zeroRuns, {
    mode: "fallback",
    primaryLabel: "Open playability.minixs.dev",
    primaryUrl: PLAYABILITY_SITE_URL,
  });

  const unknownGpu = resolvePlayabilityAction("NVIDIA GeForce RTX 5090 Ti", SAMPLE_GPUS);
  assert.deepEqual(unknownGpu, {
    mode: "fallback",
    primaryLabel: "Open playability.minixs.dev",
    primaryUrl: PLAYABILITY_SITE_URL,
  });

  const offline = resolvePlayabilityAction("NVIDIA GeForce RTX 4060 Ti", null);
  assert.deepEqual(offline, {
    mode: "fallback",
    primaryLabel: "Open playability.minixs.dev",
    primaryUrl: PLAYABILITY_SITE_URL,
  });
});

test("fetchPlayabilityGpusSession caches results for the session and handles offline/errors safely", async () => {
  resetPlayabilitySessionCacheForTests();
  let calls = 0;
  const mockOkFetch = (async () => {
    calls += 1;
    return {
      ok: true,
      json: async () => ({ gpus: SAMPLE_GPUS }),
    } as unknown as Response;
  }) as unknown as typeof fetch;

  const first = await fetchPlayabilityGpusSession(mockOkFetch);
  const second = await fetchPlayabilityGpusSession(mockOkFetch);
  assert.equal(calls, 1, "subsequent calls must reuse session memory cache");
  assert.equal(first?.length, SAMPLE_GPUS.length);
  assert.equal(second?.length, SAMPLE_GPUS.length);

  resetPlayabilitySessionCacheForTests();
  const mockOfflineFetch = (async () => {
    throw new Error("network unreachable");
  }) as unknown as typeof fetch;

  const failed = await fetchPlayabilityGpusSession(mockOfflineFetch);
  assert.equal(failed, null);
});
