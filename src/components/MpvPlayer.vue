<!-- filepath: d:\20613\Desktop\Fidelis\src\components\MpvPlayer.vue -->
<template>
  <div class="mpv-player">
    <video ref="videoEl" id="plyr" playsinline controls></video>

    <!-- mpv-like：短刻度尺 + 中间指示器固定，刻度尺滑动并裁剪 -->
    <div
      ref="speedRootEl"
      class="speed-control"
      @wheel.prevent="onWheel"
      @pointerdown.prevent="onPointerDown"
    >
      <div class="speed-bg"></div>

      <div ref="speedViewportEl" class="speed-viewport">
        <!-- 滑动的刻度尺 -->
        <div
          class="speed-ruler"
          :style="{
            width: rulerWidthPx + 'px',
            transform: `translateX(${rulerTranslatePx}px)`,
          }"
        >
          <span
            v-for="t in ticks"
            :key="t.i"
            class="ruler-tick"
            :class="{ major: t.major }"
            :style="{ left: (RULER_PADDING_PX + t.i * TICK_SPACING_PX) + 'px' }"
          >
            <i class="tick-line"></i>
            <i v-if="t.major" class="tick-label">{{ t.label }}</i>
          </span>
        </div>

        <!-- 中间固定指示器 -->
        <div class="center-marker">
          <div class="speed-bubble">{{ speed.toFixed(2) }}x</div>
          <div class="marker-line"></div>
        </div>
      </div>
    </div>
  </div>
</template>

<script lang="ts" setup>
import Plyr from "plyr";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";

const MIN = 0.25;
const MAX = 2.0;
const STEP = 0.05; // 细刻度
const MAJOR = 0.25; // 主刻度（带文字）

// 尺子外观参数（越像 mpv：越短、刻度更密一点）
const TICK_SPACING_PX = 10; // 每个 STEP 的像素间距
const RULER_PADDING_PX = 20; // 尺子左右内边距（防止最边缘贴死）
const VIEWPORT_WIDTH_PX = 240; // mpv 那种短尺大概就这个量级

const videoEl = ref<HTMLVideoElement | null>(null);

const speedRootEl = ref<HTMLDivElement | null>(null);
const speedViewportEl = ref<HTMLDivElement | null>(null);

const speed = ref<number>(1.0);
let player: Plyr | null = null;

const clamp = (v: number, min: number, max: number) => Math.min(max, Math.max(min, v));
const snap = (v: number, step: number) => Math.round(v / step) * step;

const setSpeed = (next: number) => {
  const s = snap(clamp(next, MIN, MAX), STEP);
  speed.value = Number(s.toFixed(2));
};

const tickCount = computed(() => Math.round((MAX - MIN) / STEP) + 1);

const ticks = computed(() => {
  const out: Array<{ i: number; v: number; major: boolean; label: string }> = [];
  const step100 = Math.round(STEP * 100);
  const major100 = Math.round(MAJOR * 100);

  for (let i = 0; i < tickCount.value; i++) {
    const v = Number((MIN + i * STEP).toFixed(2));
    const v100 = Math.round(v * 100);
    const major = v100 % major100 === 0;
    out.push({
      i,
      v,
      major,
      label: major ? `${v.toFixed(2)}x` : "",
    });
  }
  return out;
});

const rulerWidthPx = computed(() => {
  if (tickCount.value <= 1) return VIEWPORT_WIDTH_PX;
  return RULER_PADDING_PX * 2 + (tickCount.value - 1) * TICK_SPACING_PX;
});

/**
 * 当前速度在尺子上的位置（像素）
 * i=0 对应 MIN，i=tickCount-1 对应 MAX
 */
const currentTickIndex = computed(() => Math.round((speed.value - MIN) / STEP));
const currentPosPx = computed(() => RULER_PADDING_PX + currentTickIndex.value * TICK_SPACING_PX);

/**
 * 让 currentPosPx 对齐到 viewport 正中：translateX = center - currentPos
 * 再做 clamp，避免尺子两端拉出空白
 */
const viewportWidth = ref<number>(VIEWPORT_WIDTH_PX);

const rulerTranslatePx = computed(() => {
  const center = viewportWidth.value / 2;
  const raw = center - currentPosPx.value;

  const minTx = viewportWidth.value - rulerWidthPx.value; // 最右边对齐时（尺子向左更多）
  const maxTx = 0; // 最左边对齐时
  return clamp(raw, minTx, maxTx);
});

// 监听 viewport 宽度（自适应布局时避免错位）
let ro: ResizeObserver | null = null;

onMounted(() => {
  if (speedViewportEl.value) {
    viewportWidth.value = speedViewportEl.value.clientWidth || VIEWPORT_WIDTH_PX;
    ro = new ResizeObserver(() => {
      if (!speedViewportEl.value) return;
      viewportWidth.value = speedViewportEl.value.clientWidth || VIEWPORT_WIDTH_PX;
    });
    ro.observe(speedViewportEl.value);
  }

  player = new Plyr("#plyr", {
    controls: ["play-large", "play", "progress", "current-time", "duration", "mute", "volume", "fullscreen"],
  });

  player.source = {
    type: "video",
    sources: [
      {
        src: "http://video.localhost/23ddc64ba4f16e5d",
        type: "video/mp4",
      },
    ],
  };

  if (player?.media) player.media.playbackRate = speed.value;
});

// 滚轮：在控件上滚动左右拨动（Shift 细调）
const onWheel = (e: WheelEvent) => {
  const dir = e.deltaY > 0 ? -1 : 1; // 向下滚=减速
  const inc = e.shiftKey ? 0.01 : STEP;
  setSpeed(speed.value + dir * inc);
};

// 拖拽：指示器不动，拖动相当于“拨尺子”-> 改 speed
let dragging = false;
let dragStartX = 0;
let dragStartSpeed = 1.0;

const onPointerMove = (e: PointerEvent) => {
  if (!dragging) return;
  const dx = e.clientX - dragStartX;
  // 向右拖：加速；向左拖：减速（符合“拨动”直觉）
  const deltaSteps = dx / TICK_SPACING_PX;
  setSpeed(dragStartSpeed + deltaSteps * STEP);
};

const stopDrag = () => {
  dragging = false;
  window.removeEventListener("pointermove", onPointerMove);
  window.removeEventListener("pointerup", stopDrag);
  window.removeEventListener("pointercancel", stopDrag);
};

const onPointerDown = (e: PointerEvent) => {
  dragging = true;
  dragStartX = e.clientX;
  dragStartSpeed = speed.value;

  // 点击位置也能立即“拨一下”：按点击点相对中心的偏移换算成步进
  const vp = speedViewportEl.value;
  if (vp) {
    const rect = vp.getBoundingClientRect();
    const centerX = rect.left + rect.width / 2;
    const dx = e.clientX - centerX;
    const deltaSteps = dx / TICK_SPACING_PX;
    setSpeed(speed.value + deltaSteps * STEP);
    dragStartSpeed = speed.value; // 让后续拖拽从更新后的值开始
  }

  window.addEventListener("pointermove", onPointerMove, { passive: false });
  window.addEventListener("pointerup", stopDrag, { passive: true });
  window.addEventListener("pointercancel", stopDrag, { passive: true });
};

watch(speed, (s) => {
  if (player?.media) player.media.playbackRate = s;
  if (videoEl.value) videoEl.value.playbackRate = s;
});

onBeforeUnmount(() => {
  stopDrag();
  ro?.disconnect();
  ro = null;
  player?.destroy();
  player = null;
});
</script>

<style scoped>
.mpv-player {
  position: relative;
  width: 100%;
  max-width: 800px;
  margin: auto;
}

/* mpv-like 控件：短、扁、裁剪 */
.speed-control {
  position: absolute;
  left: 50%;
  transform: translateX(-50%);
  bottom: 58px;
  width: min(260px, calc(100% - 28px)); /* 短尺风格 */
  height: 38px;
  z-index: 10;
  cursor: ew-resize;
  user-select: none;
  touch-action: none;
}

.speed-bg {
  position: absolute;
  inset: 0;
  border-radius: 8px;
  background: rgba(20, 20, 20, 0.55);
  backdrop-filter: blur(6px);
  border: 1px solid rgba(255, 255, 255, 0.12);
}

/* 裁剪窗口：关键点 overflow hidden */
.speed-viewport {
  position: absolute;
  inset: 0;
  overflow: hidden;
  border-radius: 8px;
}

/* 真正移动的尺子 */
.speed-ruler {
  position: absolute;
  left: 0;
  top: 0;
  height: 100%;
  will-change: transform;
}

/* 每根刻度，绝对定位 */
.ruler-tick {
  position: absolute;
  bottom: 7px;
  transform: translateX(-50%);
  pointer-events: none;
}

.ruler-tick .tick-line {
  display: block;
  width: 2px;
  height: 10px;
  background: rgba(255, 255, 255, 0.55);
  border-radius: 2px;
}

.ruler-tick.major .tick-line {
  height: 16px;
  background: rgba(255, 255, 255, 0.85);
}

.ruler-tick .tick-label {
  position: absolute;
  bottom: 18px;
  left: 50%;
  transform: translateX(-50%);
  font-style: normal;
  font-size: 11px;
  color: rgba(255, 255, 255, 0.78);
  text-shadow: 0 1px 2px rgba(0, 0, 0, 0.75);
  white-space: nowrap;
}

/* 中间固定指示器 */
.center-marker {
  position: absolute;
  left: 50%;
  top: 0;
  height: 100%;
  transform: translateX(-50%);
  pointer-events: none;
}

.marker-line {
  position: absolute;
  left: 50%;
  bottom: 6px;
  transform: translateX(-50%);
  width: 2px;
  height: 20px;
  border-radius: 2px;
  background: #fff;
  box-shadow: 0 0 0 2px rgba(0, 0, 0, 0.25);
  opacity: 0.95;
}

.speed-bubble {
  position: absolute;
  top: 5px;
  left: 50%;
  transform: translateX(-50%);
  padding: 3px 10px;
  border-radius: 10px;
  background: rgba(0, 0, 0, 0.55);
  color: #fff;
  font-size: 13px;
  font-weight: 600;
  letter-spacing: 0.2px;
  border: 1px solid rgba(255, 255, 255, 0.12);
}
</style>