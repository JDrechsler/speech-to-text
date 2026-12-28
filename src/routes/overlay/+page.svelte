<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { api, isMac, type OverlayState } from "$lib/api";
  import PrivacyBadge from "$lib/PrivacyBadge.svelte";

  const MAX_BARS = 96;
  const BAR_WIDTH = 4;
  const BAR_GAP = 3;
  const BAR_RADIUS = 2;
  const WAVE_HEIGHT = 48;
  const BAR_COLOR = "rgba(10, 132, 255, 0.9)";
  const hint = isMac
    ? "⌥Space finish & paste   ·   ⌥Esc cancel"
    : "Alt+Space finish & paste   ·   Alt+Esc cancel";

  let overlay = $state<OverlayState | null>(null);
  let canvas = $state<HTMLCanvasElement | null>(null);

  const ring = new Float32Array(MAX_BARS);
  let writeIndex = 0;
  let sampleCount = 0;
  let logicalWidth = 0;
  let pixelWidth = 0;
  let pixelHeight = 0;
  let rafId = 0;

  function resetLevels() {
    ring.fill(0);
    writeIndex = 0;
    sampleCount = 0;
    scheduleDraw();
  }

  function pushLevel(level: number) {
    ring[writeIndex] = level;
    writeIndex = (writeIndex + 1) % MAX_BARS;
    if (sampleCount < MAX_BARS) sampleCount += 1;
    scheduleDraw();
  }

  function scheduleDraw() {
    if (rafId !== 0) return;
    rafId = requestAnimationFrame(draw);
  }

  function draw() {
    rafId = 0;
    if (!canvas) return;
    const width = logicalWidth || canvas.clientWidth;
    if (width <= 0) return;

    const dpr = window.devicePixelRatio || 1;
    const targetW = Math.round(width * dpr);
    const targetH = Math.round(WAVE_HEIGHT * dpr);
    if (targetW !== pixelWidth || targetH !== pixelHeight) {
      canvas.width = targetW;
      canvas.height = targetH;
      pixelWidth = targetW;
      pixelHeight = targetH;
    }

    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, WAVE_HEIGHT);

    const barCount = Math.max(1, Math.floor((width + BAR_GAP) / (BAR_WIDTH + BAR_GAP)));
    const visible = Math.min(sampleCount, barCount);
    const padCount = barCount - visible;
    const step = BAR_WIDTH + BAR_GAP;

    ctx.fillStyle = BAR_COLOR;
    ctx.beginPath();
    for (let i = 0; i < barCount; i++) {
      let level = 0;
      if (i >= padCount) {
        const offset = visible - (i - padCount);
        const ringIndex = (writeIndex - offset + MAX_BARS) % MAX_BARS;
        level = ring[ringIndex];
      }
      const height = Math.max(4, Math.sqrt(level) * WAVE_HEIGHT);
      const y = (WAVE_HEIGHT - height) / 2;
      ctx.roundRect(i * step, y, BAR_WIDTH, height, BAR_RADIUS);
    }
    ctx.fill();
  }

  onMount(() => {
    api.overlayState().then((current) => (overlay = current));
    const unlistenState = listen<OverlayState>("overlay-state", (event) => {
      if (event.payload.phase === "recording" && overlay?.phase !== "recording") resetLevels();
      overlay = event.payload;
    });
    const unlistenLevel = listen<number>("level", (event) => {
      pushLevel(event.payload);
    });
    const resizeObserver = new ResizeObserver((entries) => {
      const nextWidth = entries[0]?.contentRect.width ?? 0;
      if (nextWidth !== logicalWidth) {
        logicalWidth = nextWidth;
        scheduleDraw();
      }
    });
    if (canvas) {
      logicalWidth = canvas.clientWidth;
      resizeObserver.observe(canvas);
      scheduleDraw();
    }
    const dragWindow = (event: MouseEvent) => {
      if (event.button === 0) getCurrentWindow().startDragging();
    };
    if (!isMac) window.addEventListener("mousedown", dragWindow);
    return () => {
      if (rafId !== 0) cancelAnimationFrame(rafId);
      resizeObserver.disconnect();
      unlistenState.then((stop) => stop());
      unlistenLevel.then((stop) => stop());
      window.removeEventListener("mousedown", dragWindow);
    };
  });
</script>

<div class="panel">
  <div class="top">
    <span class="phase">{overlay?.phase === "finishing" ? "Finishing…" : "Listening…"}</span>
    <canvas class="wave" bind:this={canvas}></canvas>
  </div>
  <div class="bottom">
    {#if overlay?.status}
      <span class="status">{overlay.status}</span>
    {:else if overlay?.contextLine}
      <span class="context">{overlay.contextLine}</span>
    {:else}
      <span class="hint">{hint}</span>
    {/if}
    <span class="spacer"></span>
    {#if overlay}
      <PrivacyBadge isLocal={overlay.engineBadge.isLocal} text={overlay.engineBadge.text} />
      {#if overlay.rewriteBadge}
        <PrivacyBadge isLocal={overlay.rewriteBadge.isLocal} text={overlay.rewriteBadge.text} />
      {/if}
    {/if}
    {#if overlay?.phase === "recording"}
      <span class="rec"><span class="dot"></span>REC</span>
    {/if}
  </div>
</div>

<style>
  :global(html),
  :global(body) {
    margin: 0;
    background: transparent;
    overflow: hidden;
    font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif;
    --local: #30d158;
    --cloud: #ff9f0a;
    user-select: none;
    cursor: default;
  }
  .panel {
    box-sizing: border-box;
    width: 560px;
    height: 106px;
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    border-radius: 18px;
    background: rgba(0, 0, 0, 0.82);
    border: 1px solid rgba(255, 255, 255, 0.12);
    color: #fff;
  }
  .top {
    display: flex;
    align-items: center;
    gap: 14px;
  }
  .phase {
    font-size: 14px;
    color: #8e8e93;
    white-space: nowrap;
  }
  .wave {
    flex: 1;
    min-width: 0;
    height: 48px;
    display: block;
  }
  .bottom {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 11px;
  }
  .status {
    color: #ffd60a;
    overflow: hidden;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
  }
  .context {
    color: #aeaeb2;
    font-weight: 500;
  }
  .hint {
    color: #8e8e93;
    white-space: pre;
  }
  .spacer {
    flex: 1;
  }
  .rec {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: #ff453a;
    font-weight: 600;
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: #ff453a;
  }
</style>
