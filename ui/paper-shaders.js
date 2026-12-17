// Official @paper-design/shaders@0.0.84 runtime wrapper for J.A.R.V.I.S. Mark IX
// Powers the obsidian HUD bubble & top jewel with:
// 1. GrainGradient (shape: "corners", colors: ["#7300ff", "#eba8ff", "#00bfff", "#2b00ff"], colorBack: "#000000")
// 2. Heatmap Diamond (image: Paper diamond SVG, colors: ["#112069", "#1f3ca3", "#3265e7", "#6bd8ff", "#ffe77a", "#ff9a1f", "#ff4d00"], colorBack: "#000000")
// Inactive layers and retracted widget state pause rAF via setSpeed(0) for 0.0% idle GPU usage.

import { ShaderMount } from "./vendor/paper-shaders/shader-mount.js";
import { getShaderColorFromString } from "./vendor/paper-shaders/get-shader-color-from-string.js";
import { getShaderNoiseTexture } from "./vendor/paper-shaders/get-shader-noise-texture.js";
import { ShaderFitOptions, defaultObjectSizing } from "./vendor/paper-shaders/shader-sizing.js";
import {
  grainGradientFragmentShader,
  GrainGradientShapes,
} from "./vendor/paper-shaders/shaders/grain-gradient.js";
import {
  heatmapFragmentShader,
  toProcessedHeatmap,
} from "./vendor/paper-shaders/shaders/heatmap.js";

const DIAMOND_SVG = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1000 1000" width="1000" height="1000"><polygon points="500,126 874,500 500,874 126,500" fill="#000"/></svg>`;

const GRAIN_COLORS = ["#7300ff", "#eba8ff", "#00bfff", "#2b00ff"].map(getShaderColorFromString);
const HEAT_COLORS = [
  "#112069",
  "#1f3ca3",
  "#3265e7",
  "#6bd8ff",
  "#ffe77a",
  "#ff9a1f",
  "#ff4d00",
].map(getShaderColorFromString);
const COLOR_BACK = getShaderColorFromString("#000000");

function waitForImage(img) {
  return new Promise((resolve, reject) => {
    if (img.complete && img.naturalWidth > 0) {
      resolve(img);
      return;
    }
    const onLoad = () => {
      cleanup();
      resolve(img);
    };
    const onErr = (err) => {
      cleanup();
      reject(err || new Error("Image failed to load"));
    };
    const cleanup = () => {
      img.removeEventListener("load", onLoad);
      img.removeEventListener("error", onErr);
    };
    img.addEventListener("load", onLoad);
    img.addEventListener("error", onErr);
  });
}

async function loadNoiseTexture() {
  const img = getShaderNoiseTexture();
  if (!img) return null;
  try {
    if (typeof img.decode === "function") {
      await img.decode();
      return img;
    }
  } catch (_) {}
  return waitForImage(img);
}

async function buildProcessedDiamondImage() {
  const svgBlob = new Blob([DIAMOND_SVG], { type: "image/svg+xml" });
  const { blob } = await toProcessedHeatmap(svgBlob);
  const url = URL.createObjectURL(blob);
  const img = new Image();
  img.src = url;
  await waitForImage(img);
  return { img, url };
}

function makeSizingUniforms({ fit = "contain", scale = 1 }) {
  return {
    u_fit: ShaderFitOptions[fit] ?? ShaderFitOptions.contain,
    u_scale: scale,
    u_rotation: defaultObjectSizing.rotation,
    u_offsetX: defaultObjectSizing.offsetX,
    u_offsetY: defaultObjectSizing.offsetY,
    u_originX: defaultObjectSizing.originX,
    u_originY: defaultObjectSizing.originY,
    u_worldWidth: defaultObjectSizing.worldWidth,
    u_worldHeight: defaultObjectSizing.worldHeight,
  };
}

function makeGrainUniforms(noiseTexture, { fit = "cover", scale = 1.0 } = {}) {
  return {
    ...makeSizingUniforms({ fit, scale }),
    u_colorBack: COLOR_BACK,
    u_colors: GRAIN_COLORS,
    u_colorsCount: GRAIN_COLORS.length,
    u_softness: 0.5,
    u_intensity: 0.5,
    u_noise: 0.25,
    u_shape: GrainGradientShapes.corners,
    u_noiseTexture: noiseTexture,
  };
}

function makeHeatmapUniforms(diamondImg, { fit = "contain", scale = 0.75 } = {}) {
  return {
    ...makeSizingUniforms({ fit, scale }),
    u_image: diamondImg,
    u_contour: 0.5,
    u_angle: 0,
    u_noise: 0,
    u_innerGlow: 0.5,
    u_outerGlow: 0.5,
    u_colorBack: COLOR_BACK,
    u_colors: HEAT_COLORS,
    u_colorsCount: HEAT_COLORS.length,
  };
}

export class PaperBubbleShaders {
  constructor({ orbButton, glassBubble, orbGrainEl, orbHeatEl, bubbleGrainEl, bubbleHeatEl }) {
    this.orbButton = orbButton;
    this.glassBubble = glassBubble;
    this.orbGrainEl = orbGrainEl;
    this.orbHeatEl = orbHeatEl;
    this.bubbleGrainEl = bubbleGrainEl;
    this.bubbleHeatEl = bubbleHeatEl;

    this.mounts = {
      orbGrain: null,
      orbHeat: null,
      bubbleGrain: null,
      bubbleHeat: null,
    };
    this.ready = false;
    this.paused = false;
    this.mode = "grain"; // "grain" | "heatmap"
    this.stateKind = "idle"; // "idle" | "listening" | "thinking" | "speaking" | "result"
    this.smoothAudio = 0;
    this.diamondObjectUrl = null;

    this.initPromise = this.init().catch((err) => {
      console.warn("PaperBubbleShaders fallback mode:", err);
    });
  }

  async init() {
    const [noiseImg, diamondAsset] = await Promise.all([
      loadNoiseTexture(),
      buildProcessedDiamondImage(),
    ]);
    this.diamondObjectUrl = diamondAsset.url;

    const glOpts = {
      alpha: true,
      antialias: true,
      powerPreference: "low-power",
    };

    if (this.orbGrainEl && noiseImg) {
      this.mounts.orbGrain = new ShaderMount(
        this.orbGrainEl,
        grainGradientFragmentShader,
        makeGrainUniforms(noiseImg, { fit: "cover", scale: 1.25 }),
        glOpts,
        this.paused || this.mode !== "grain" ? 0 : 1,
        0,
        2,
        180000
      );
    }

    if (this.orbHeatEl && diamondAsset?.img) {
      this.mounts.orbHeat = new ShaderMount(
        this.orbHeatEl,
        heatmapFragmentShader,
        makeHeatmapUniforms(diamondAsset.img, { fit: "contain", scale: 0.92 }),
        glOpts,
        this.paused || this.mode !== "heatmap" ? 0 : 1,
        0,
        2,
        180000,
        ["u_image"]
      );
    }

    if (this.bubbleGrainEl && noiseImg) {
      this.mounts.bubbleGrain = new ShaderMount(
        this.bubbleGrainEl,
        grainGradientFragmentShader,
        makeGrainUniforms(noiseImg, { fit: "cover", scale: 1.0 }),
        glOpts,
        this.paused || this.mode !== "grain" ? 0 : 1,
        0,
        1.5,
        360000
      );
    }

    if (this.bubbleHeatEl && diamondAsset?.img) {
      this.mounts.bubbleHeat = new ShaderMount(
        this.bubbleHeatEl,
        heatmapFragmentShader,
        makeHeatmapUniforms(diamondAsset.img, { fit: "contain", scale: 0.75 }),
        glOpts,
        this.paused || this.mode !== "heatmap" ? 0 : 1,
        0,
        1.5,
        360000,
        ["u_image"]
      );
    }

    this.ready = true;
    this.applyState();
  }

  setVisualState(stateName) {
    this.stateKind = stateName || "idle";
    this.mode = stateName === "thinking" ? "heatmap" : "grain";
    this.applyState();
  }

  setAudioLevel(level) {
    const clamped = Math.max(0, Math.min(1, Number(level) || 0));
    this.smoothAudio += (clamped - this.smoothAudio) * 0.36;
    if (!this.ready || this.paused || this.mode !== "grain") return;

    const intensity = 0.5 + this.smoothAudio * 0.44;
    const softness = 0.5 - this.smoothAudio * 0.14;
    const speed = 1.0 + this.smoothAudio * 1.45;

    for (const m of [this.mounts.orbGrain, this.mounts.bubbleGrain]) {
      if (!m) continue;
      m.setUniforms({
        u_intensity: intensity,
        u_softness: softness,
      });
      m.setSpeed(speed);
    }
  }

  pause() {
    this.paused = true;
    for (const m of Object.values(this.mounts)) {
      m?.setSpeed(0);
    }
  }

  resume() {
    this.paused = false;
    this.applyState();
  }

  applyState() {
    const isHeat = this.mode === "heatmap";
    this.orbButton?.classList.toggle("shader-mode-heatmap", isHeat);
    this.glassBubble?.classList.toggle("shader-mode-heatmap", isHeat);

    if (!this.ready) return;

    if (this.paused) {
      for (const m of Object.values(this.mounts)) {
        m?.setSpeed(0);
      }
      return;
    }

    if (isHeat) {
      this.mounts.orbGrain?.setSpeed(0);
      this.mounts.bubbleGrain?.setSpeed(0);
      this.mounts.orbHeat?.setSpeed(1.1);
      this.mounts.bubbleHeat?.setSpeed(1.0);
    } else {
      this.mounts.orbHeat?.setSpeed(0);
      this.mounts.bubbleHeat?.setSpeed(0);
      const baseSpeed = this.stateKind === "listening" || this.stateKind === "speaking" ? 1.25 : 1.0;
      const baseIntensity = this.stateKind === "listening" ? 0.62 : 0.5;
      for (const m of [this.mounts.orbGrain, this.mounts.bubbleGrain]) {
        if (!m) continue;
        m.setUniforms({ u_intensity: baseIntensity, u_softness: 0.5 });
        m.setSpeed(baseSpeed);
      }
    }
  }
}
