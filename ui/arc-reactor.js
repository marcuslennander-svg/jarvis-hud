// Hardware-accelerated, low-CPU Skydive + Siri Iridescent Orb Renderer
// Matches the Figma Orb component: blurred angular rainbow halo + white specular ring + luminous radial core.
// Throttles FPS when idle and pauses completely when document is hidden.

export class ArcReactorRenderer {
  constructor(canvas) {
    this.canvas = canvas;
    this.ctx = canvas.getContext("2d");
    this.state = "idle"; // "idle" | "listening" | "processing" | "thinking" | "result" | "recon"
    this.audioLevel = 0;
    this.phase = 0;
    this.running = true;
    this.lastFrame = 0;

    document.addEventListener("visibilitychange", () => {
      if (!document.hidden && this.running) {
        this.lastFrame = performance.now();
        requestAnimationFrame((t) => this.loop(t));
      }
    });

    requestAnimationFrame((t) => this.loop(t));
  }

  setState(nextState) {
    this.state = nextState || "idle";
  }

  setAudioLevel(level) {
    this.audioLevel = Math.max(0, Math.min(1, level));
  }

  loop(now) {
    if (!this.running || document.hidden) return;

    const isIdle = this.state === "idle";
    const targetInterval = isIdle ? 42 : 20; // ~24 FPS idle, ~50 FPS active
    const dt = now - this.lastFrame;
    if (dt >= targetInterval) {
      this.lastFrame = now;
      const speed =
        this.state === "processing" || this.state === "thinking"
          ? 3.2
          : this.state === "listening"
          ? 1.9 + this.audioLevel * 2.8
          : this.state === "result" || this.state === "recon"
          ? 1.6
          : 0.55;
      this.phase += (Math.min(dt, 100) / 1000) * speed;
      this.draw();
    }

    requestAnimationFrame((t) => this.loop(t));
  }

  draw() {
    const { canvas, ctx, phase, state, audioLevel } = this;
    if (!canvas || !ctx) return;

    const dpr = window.devicePixelRatio || 1;
    const cssW = canvas.clientWidth || 76;
    const cssH = canvas.clientHeight || 76;
    if (
      canvas.width !== Math.round(cssW * dpr) ||
      canvas.height !== Math.round(cssH * dpr)
    ) {
      canvas.width = Math.round(cssW * dpr);
      canvas.height = Math.round(cssH * dpr);
    }

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.clearRect(0, 0, cssW, cssH);

    const cx = cssW / 2;
    const cy = cssH / 2;
    const baseR = Math.min(cx, cy) * 0.72;

    const isListening = state === "listening";
    const isThinking = state === "processing" || state === "thinking";
    const isResult = state === "result" || state === "recon";

    const breathe = isListening
      ? 1 + audioLevel * 0.17 + Math.sin(phase * 5.2) * 0.045
      : isThinking
      ? 1 + Math.sin(phase * 4.2) * 0.055
      : 1 + Math.sin(phase * 2.1) * 0.035;

    // 1. Soft Outer Ambient Glow (Siri / Apple Intelligence multi-hue aura)
    const haloR = baseR * 1.18 * breathe;
    const ambientGrad = ctx.createRadialGradient(cx, cy, baseR * 0.2, cx, cy, haloR * 1.15);
    if (isListening) {
      ambientGrad.addColorStop(0, "rgba(52, 199, 89, 0.50)");
      ambientGrad.addColorStop(0.55, "rgba(90, 200, 250, 0.25)");
      ambientGrad.addColorStop(1, "rgba(0, 0, 0, 0)");
    } else if (isResult) {
      ambientGrad.addColorStop(0, "rgba(255, 159, 10, 0.45)");
      ambientGrad.addColorStop(0.55, "rgba(90, 200, 250, 0.25)");
      ambientGrad.addColorStop(1, "rgba(0, 0, 0, 0)");
    } else {
      ambientGrad.addColorStop(0, "rgba(90, 200, 250, 0.45)");
      ambientGrad.addColorStop(0.5, "rgba(175, 82, 222, 0.25)");
      ambientGrad.addColorStop(1, "rgba(0, 0, 0, 0)");
    }
    ctx.fillStyle = ambientGrad;
    ctx.beginPath();
    ctx.arc(cx, cy, haloR * 1.15, 0, Math.PI * 2);
    ctx.fill();

    // 2. Rotating Blurred Angular Gradient Halo (#5AC8FA -> #AF52DE -> #FF2D92 -> #FF9F0A -> #5AC8FA)
    ctx.save();
    ctx.translate(cx, cy);
    ctx.rotate(phase * 0.85);
    ctx.filter = "blur(6px)";

    const stops = isListening
      ? [
          [0, "#34C759"],
          [0.28, "#5AC8FA"],
          [0.58, "#AF52DE"],
          [0.82, "#5AC8FA"],
          [1, "#34C759"],
        ]
      : [
          [0, "#5AC8FA"],
          [0.25, "#AF52DE"],
          [0.5, "#FF2D92"],
          [0.75, "#FF9F0A"],
          [1, "#5AC8FA"],
        ];

    let angGrad;
    if (typeof ctx.createConicGradient === "function") {
      angGrad = ctx.createConicGradient(0, 0, 0);
      for (const [pos, col] of stops) {
        angGrad.addColorStop(pos, col);
      }
    } else {
      angGrad = ctx.createLinearGradient(-haloR, -haloR, haloR, haloR);
      angGrad.addColorStop(0, "#5AC8FA");
      angGrad.addColorStop(0.5, "#AF52DE");
      angGrad.addColorStop(1, "#FF2D92");
    }

    ctx.globalAlpha = isListening || isThinking ? 0.95 : 0.82;
    ctx.fillStyle = angGrad;
    ctx.beginPath();
    ctx.arc(0, 0, baseR * 0.98 * breathe, 0, Math.PI * 2);
    ctx.fill();
    ctx.filter = "none";
    ctx.restore();

    // 3. Counter-Rotating Translucent White Specular Ring
    ctx.save();
    ctx.translate(cx, cy);
    ctx.rotate(-phase * 1.15);
    const ringR = baseR * 0.84 * breathe;
    if (typeof ctx.createConicGradient === "function") {
      const ringGrad = ctx.createConicGradient(0, 0, 0);
      ringGrad.addColorStop(0, "rgba(255, 255, 255, 0.92)");
      ringGrad.addColorStop(0.48, "rgba(255, 255, 255, 0.06)");
      ringGrad.addColorStop(1, "rgba(255, 255, 255, 0.92)");
      ctx.strokeStyle = ringGrad;
    } else {
      ctx.strokeStyle = "rgba(255, 255, 255, 0.72)";
    }
    ctx.lineWidth = 1.6;
    ctx.beginPath();
    ctx.arc(0, 0, ringR, 0, Math.PI * 2);
    ctx.stroke();
    ctx.restore();

    // 4. Luminous Radial Core (#FFFFFF -> #9BE7FF -> #3A3AFF with crisp 1px rim)
    const coreR = baseR * 0.66 * breathe;
    const coreGrad = ctx.createRadialGradient(
      cx - coreR * 0.14,
      cy - coreR * 0.16,
      coreR * 0.05,
      cx,
      cy,
      coreR
    );
    if (isResult) {
      coreGrad.addColorStop(0, "rgba(255, 255, 255, 1)");
      coreGrad.addColorStop(0.48, "rgba(186, 238, 255, 0.98)");
      coreGrad.addColorStop(0.84, "rgba(90, 200, 250, 0.96)");
      coreGrad.addColorStop(1, "rgba(255, 159, 10, 0.92)");
    } else {
      coreGrad.addColorStop(0, "rgba(255, 255, 255, 1)");
      coreGrad.addColorStop(0.45, "#9BE7FF");
      coreGrad.addColorStop(1, "#3A3AFF");
    }

    ctx.fillStyle = coreGrad;
    ctx.beginPath();
    ctx.arc(cx, cy, coreR, 0, Math.PI * 2);
    ctx.fill();

    ctx.strokeStyle = "rgba(255, 255, 255, 0.62)";
    ctx.lineWidth = 1.1;
    ctx.beginPath();
    ctx.arc(cx, cy, coreR, 0, Math.PI * 2);
    ctx.stroke();

    ctx.restore();
  }
}

export const SiriOrbRenderer = ArcReactorRenderer;
