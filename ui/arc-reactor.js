// Hardware-accelerated, ultra-low-CPU Stark Arc Reactor Canvas Renderer
// Automatically pauses animation loop when document is hidden and lowers FPS when idle!

export class ArcReactorRenderer {
  constructor(canvas) {
    this.canvas = canvas;
    this.ctx = canvas.getContext("2d");
    this.state = "idle"; // "idle" | "listening" | "processing" | "recon"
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
    this.state = nextState;
  }

  setAudioLevel(level) {
    this.audioLevel = Math.max(0, Math.min(1, level));
  }

  loop(now) {
    if (!this.running || document.hidden) return;

    // Resource saver: 24 FPS when idle, 50 FPS when actively listening/processing
    const targetInterval = this.state === "idle" ? 42 : 20;
    const dt = now - this.lastFrame;
    if (dt >= targetInterval) {
      this.lastFrame = now;
      const speed =
        this.state === "processing"
          ? 2.8
          : this.state === "listening"
          ? 1.9 + this.audioLevel * 2.5
          : this.state === "recon"
          ? 2.3
          : 0.55;
      this.phase += (Math.min(dt, 100) / 1000) * speed;
      this.draw();
    }

    requestAnimationFrame((t) => this.loop(t));
  }

  draw() {
    const { canvas, ctx, phase, state, audioLevel } = this;
    const dpr = window.devicePixelRatio || 1;
    const cssW = canvas.clientWidth || 110;
    const cssH = canvas.clientHeight || 110;
    if (canvas.width !== Math.round(cssW * dpr) || canvas.height !== Math.round(cssH * dpr)) {
      canvas.width = Math.round(cssW * dpr);
      canvas.height = Math.round(cssH * dpr);
    }

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.clearRect(0, 0, cssW, cssH);

    const cx = cssW / 2;
    const cy = cssH / 2;
    const R = Math.min(cx, cy) * 0.9;

    // Color palette shifts subtly by tactical state
    let primary = "34, 211, 238"; // Stark Cyan
    let accent = "245, 158, 11"; // Mark VII Gold
    if (state === "listening") {
      primary = "56, 239, 255";
      accent = "52, 211, 153";
    } else if (state === "processing") {
      primary = "251, 191, 36";
      accent = "34, 211, 238";
    } else if (state === "recon") {
      primary = "56, 189, 248";
      accent = "250, 204, 21";
    }

    const pulse =
      state === "listening"
        ? 1 + audioLevel * 0.16 + Math.sin(phase * 5) * 0.04
        : 1 + Math.sin(phase * 2.2) * 0.035;

    // 1. Ambient outer radial glow
    const bgGrad = ctx.createRadialGradient(cx, cy, R * 0.05, cx, cy, R * 1.04);
    bgGrad.addColorStop(0, `rgba(${primary}, 0.52)`);
    bgGrad.addColorStop(0.45, `rgba(${primary}, 0.14)`);
    bgGrad.addColorStop(1, "rgba(0, 0, 0, 0)");
    ctx.fillStyle = bgGrad;
    ctx.beginPath();
    ctx.arc(cx, cy, R * 1.04, 0, Math.PI * 2);
    ctx.fill();

    // 2. Outer Vernier Telemetry Ring (segmented arcs)
    ctx.save();
    ctx.translate(cx, cy);
    ctx.rotate(phase * 0.45);
    ctx.strokeStyle = `rgba(${primary}, 0.45)`;
    ctx.lineWidth = Math.max(1.2, R * 0.025);
    for (let i = 0; i < 4; i++) {
      const start = i * (Math.PI / 2) + 0.14;
      const end = start + Math.PI / 2 - 0.28;
      ctx.beginPath();
      ctx.arc(0, 0, R * 0.94, start, end);
      ctx.stroke();
    }
    // Gold cardinal ticks
    ctx.strokeStyle = `rgba(${accent}, 0.85)`;
    ctx.lineWidth = Math.max(1.5, R * 0.035);
    for (let i = 0; i < 4; i++) {
      const a = i * (Math.PI / 2);
      ctx.beginPath();
      ctx.moveTo(Math.cos(a) * R * 0.87, Math.sin(a) * R * 0.87);
      ctx.lineTo(Math.cos(a) * R * 0.99, Math.sin(a) * R * 0.99);
      ctx.stroke();
    }
    ctx.restore();

    // 3. 10 Palladium Arc Reactor Coils Ring
    ctx.save();
    ctx.translate(cx, cy);
    ctx.rotate(-phase * 0.3);
    const coils = 10;
    for (let i = 0; i < coils; i++) {
      const a0 = (i / coils) * Math.PI * 2 + 0.055;
      const a1 = ((i + 1) / coils) * Math.PI * 2 - 0.055;
      ctx.beginPath();
      ctx.arc(0, 0, R * 0.68 * pulse, a0, a1);
      ctx.strokeStyle = `rgba(${primary}, 0.88)`;
      ctx.lineWidth = R * 0.15;
      ctx.stroke();
    }
    ctx.restore();

    // 4. Counter-rotating inner targeting ring
    ctx.save();
    ctx.translate(cx, cy);
    ctx.rotate(phase * 0.95);
    ctx.setLineDash([R * 0.14, R * 0.08]);
    ctx.strokeStyle = `rgba(${accent}, 0.72)`;
    ctx.lineWidth = Math.max(1.2, R * 0.03);
    ctx.beginPath();
    ctx.arc(0, 0, R * 0.46, 0, Math.PI * 2);
    ctx.stroke();
    ctx.setLineDash([]);

    // Mark VI / VII Triangular Core Matrix hint
    ctx.strokeStyle = `rgba(224, 247, 255, 0.75)`;
    ctx.lineWidth = Math.max(1.1, R * 0.025);
    ctx.beginPath();
    for (let i = 0; i < 3; i++) {
      const a = (i * Math.PI * 2) / 3 + Math.PI / 2;
      const vx = Math.cos(a) * R * 0.34;
      const vy = Math.sin(a) * R * 0.34;
      if (i === 0) ctx.moveTo(vx, vy);
      else ctx.lineTo(vx, vy);
    }
    ctx.closePath();
    ctx.stroke();
    ctx.restore();

    // 5. Incandescent Plasma Core
    const coreGrad = ctx.createRadialGradient(cx, cy, 0, cx, cy, R * 0.28 * pulse);
    coreGrad.addColorStop(0, "rgba(255, 255, 255, 0.98)");
    coreGrad.addColorStop(0.5, `rgba(${primary}, 0.92)`);
    coreGrad.addColorStop(1, `rgba(${primary}, 0.05)`);
    ctx.fillStyle = coreGrad;
    ctx.beginPath();
    ctx.arc(cx, cy, R * 0.28 * pulse, 0, Math.PI * 2);
    ctx.fill();

    ctx.restore();
  }
}
