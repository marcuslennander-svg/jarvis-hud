// Zero-dependency WebGL Paper Shaders renderer implementing:
// 1. Grain Gradient (shaders.paper.design/grain-gradient) — Idle, Listening, AI Speaking
// 2. Heatmap (shaders.paper.design/heatmap) — Thinking, Searching, Computer-Use
// Automatically pauses requestAnimationFrame when retracted off-screen for 0.0% idle resource usage.

const VERT_SRC = `
attribute vec2 a_pos;
varying vec2 v_uv;
void main() {
  v_uv = a_pos * 0.5 + 0.5;
  gl_Position = vec4(a_pos, 0.0, 1.0);
}
`;

const FRAG_SRC = `
precision mediump float;
varying vec2 v_uv;

uniform vec2 u_res;
uniform float u_time;
uniform float u_modeMix;     // 0.0 = Grain Gradient, 1.0 = Heatmap
uniform float u_audio;       // 0.0 .. 1.0 live mic or AI voice level
uniform float u_stateKind;   // 0.0 = idle, 1.0 = listening, 2.0 = speaking
uniform float u_isRibbon;    // 0.0 = circular orb, 1.0 = top aura ribbon

float hash(vec2 p) {
  p = fract(p * vec2(123.34, 456.21));
  p += dot(p, p + 45.32);
  return fract(p.x * p.y);
}

float noise2(vec2 p) {
  vec2 i = floor(p);
  vec2 f = fract(p);
  f = f * f * (3.0 - 2.0 * f);
  float a = hash(i);
  float b = hash(i + vec2(1.0, 0.0));
  float c = hash(i + vec2(0.0, 1.0));
  float d = hash(i + vec2(1.0, 1.0));
  return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}

float fbm(vec2 p) {
  float v = 0.0;
  float a = 0.5;
  for (int i = 0; i < 3; i++) {
    v += a * noise2(p);
    p *= 2.05;
    a *= 0.5;
  }
  return v;
}

// Paper Grain Gradient palette interpolation
vec3 grainGradientColor(vec2 uv, float t, float audio, float stateKind, float grain) {
  vec2 warp = vec2(
    fbm(uv * 2.1 + vec2(t * 0.42, -t * 0.28)),
    fbm(uv * 2.3 + vec2(-t * 0.31, t * 0.37) + 4.2)
  );
  vec2 q = uv + (warp - 0.5) * (0.48 + audio * 0.45);
  float band1 = sin(q.x * 3.1 + q.y * 2.4 + t * 1.1) * 0.5 + 0.5;
  float band2 = cos(q.x * 2.2 - q.y * 3.0 - t * 0.9) * 0.5 + 0.5;

  // Base Paper Grain Gradient colors: #7300ff, #eba8ff, #00bfff, #2b00ff
  vec3 cViolet = vec3(0.451, 0.000, 1.000); // #7300ff
  vec3 cOrchid = vec3(0.922, 0.659, 1.000); // #eba8ff
  vec3 cCyan   = vec3(0.000, 0.749, 1.000); // #00bfff
  vec3 cIndigo = vec3(0.169, 0.000, 1.000); // #2b00ff

  // Shift subtly for Listening (emerald/cyan energy) or AI Speaking (warm rose/orchid/cyan)
  if (stateKind > 0.5 && stateKind < 1.5) {
    cViolet = mix(cViolet, vec3(0.204, 0.780, 0.349), 0.55); // #34C759
    cOrchid = mix(cOrchid, vec3(0.353, 0.784, 0.980), 0.45);
  } else if (stateKind >= 1.5) {
    cOrchid = mix(cOrchid, vec3(1.000, 0.373, 0.635), 0.45 + audio * 0.35);
    cCyan   = mix(cCyan,   vec3(0.420, 0.850, 1.000), 0.4);
  }

  vec3 col = mix(cIndigo, cViolet, smoothstep(0.12, 0.88, band1));
  col = mix(col, cCyan, smoothstep(0.25, 0.92, band2) * (0.68 + audio * 0.32));
  col = mix(col, cOrchid, pow(clamp(band1 * band2 * 1.45, 0.0, 1.0), 1.6) * (0.62 + audio * 0.38));

  // Paper fine analog grain
  col += (grain - 0.5) * 0.16;
  return clamp(col, 0.0, 1.0);
}

// Paper Heatmap 7-stop thermal palette:
// #112069 -> #1f3ca3 -> #3265e7 -> #6bd8ff -> #ffe77a -> #ff9a1f -> #ff4d00
vec3 heatmapRamp(float x) {
  vec3 c0 = vec3(0.067, 0.125, 0.412); // #112069
  vec3 c1 = vec3(0.122, 0.235, 0.639); // #1f3ca3
  vec3 c2 = vec3(0.196, 0.396, 0.906); // #3265e7
  vec3 c3 = vec3(0.420, 0.847, 1.000); // #6bd8ff
  vec3 c4 = vec3(1.000, 0.906, 0.478); // #ffe77a
  vec3 c5 = vec3(1.000, 0.604, 0.122); // #ff9a1f
  vec3 c6 = vec3(1.000, 0.302, 0.000); // #ff4d00

  float t = clamp(x, 0.0, 1.0) * 6.0;
  if (t < 1.0) return mix(c0, c1, t);
  if (t < 2.0) return mix(c1, c2, t - 1.0);
  if (t < 3.0) return mix(c2, c3, t - 2.0);
  if (t < 4.0) return mix(c3, c4, t - 3.0);
  if (t < 5.0) return mix(c4, c5, t - 4.0);
  return mix(c5, c6, t - 5.0);
}

vec3 heatmapColor(vec2 p, float r, float t, float grain) {
  float ang = atan(p.y, p.x);
  float wave = sin(ang * 3.0 - t * 3.6 + r * 6.5) * 0.12
             + cos(ang * 5.0 + t * 2.4 - r * 4.2) * 0.07;
  float turb = (fbm(p * 3.2 + vec2(t * 0.9, -t * 0.7)) - 0.5) * 0.24;

  // Inner thermal core + directional contour rings
  float heat = 1.02 - smoothstep(0.0, 0.95, r) * 0.92 + wave + turb;
  float contour = abs(sin((r * 10.5 - t * 2.2 + turb * 2.0) * 3.14159));
  heat += smoothstep(0.82, 0.99, contour) * 0.14;

  vec3 col = heatmapRamp(heat);
  col += (grain - 0.5) * 0.08;
  return clamp(col, 0.0, 1.0);
}

void main() {
  vec2 p = v_uv * 2.0 - 1.0;
  if (u_res.x > u_res.y) {
    p.x *= u_res.x / max(u_res.y, 1.0);
  } else {
    p.y *= u_res.y / max(u_res.x, 1.0);
  }

  float grain = hash(gl_FragCoord.xy + fract(u_time * 37.0) * 200.0);

  if (u_isRibbon > 0.5) {
    vec2 uvFlow = vec2(v_uv.x * 1.4 - u_time * 0.25, v_uv.y);
    vec3 gCol = grainGradientColor(uvFlow, u_time, u_audio, u_stateKind, grain);
    float heatX = 0.55 + 0.35 * sin(v_uv.x * 6.2831 - u_time * 3.2)
                       + 0.12 * cos(v_uv.x * 12.0 + u_time * 2.1);
    vec3 hCol = heatmapRamp(clamp(heatX, 0.08, 0.98));
    vec3 col = mix(gCol, hCol, u_modeMix);
    float edgeMask = smoothstep(0.0, 0.12, v_uv.x) * smoothstep(1.0, 0.88, v_uv.x);
    float vMask = smoothstep(0.0, 0.3, v_uv.y) * smoothstep(1.0, 0.0, v_uv.y);
    float alpha = edgeMask * (0.45 + 0.55 * vMask) * (0.42 + u_modeMix * 0.45 + u_audio * 0.45);
    gl_FragColor = vec4(col, clamp(alpha, 0.0, 0.96));
    return;
  }

  float pulse = 1.0 + u_audio * 0.11 + sin(u_time * 2.4) * 0.022;
  float r = length(p) / pulse;

  vec3 gCol = grainGradientColor(p * 0.5 + 0.5, u_time, u_audio, u_stateKind, grain);
  vec3 hCol = heatmapColor(p, r, u_time, grain);
  vec3 col = mix(gCol, hCol, u_modeMix);

  // Luminous core highlight + outer specular rim
  float coreGlow = exp(-r * r * 5.2);
  col = mix(col, vec3(1.0), coreGlow * (0.58 + u_audio * 0.25));
  float rim = smoothstep(0.66, 0.72, r) * (1.0 - smoothstep(0.72, 0.79, r));
  col += vec3(1.0) * rim * 0.52;

  // Soft outer halo falloff
  float bodyAlpha = 1.0 - smoothstep(0.70, 0.76, r);
  float haloAlpha = exp(-max(r - 0.65, 0.0) * 4.8) * (0.46 + u_audio * 0.28 + u_modeMix * 0.18);
  float totalAlpha = clamp(max(bodyAlpha, haloAlpha), 0.0, 1.0) * (1.0 - smoothstep(0.92, 1.0, length(p)));

  gl_FragColor = vec4(col, totalAlpha);
}
`;

export class PaperShaderRenderer {
  constructor(canvas, { isRibbon = false } = {}) {
    this.canvas = canvas;
    this.isRibbon = isRibbon;
    this.modeMix = 0.0;       // current interpolated (0=grain, 1=heatmap)
    this.targetModeMix = 0.0; // target
    this.stateKind = 0.0;     // 0=idle, 1=listening, 2=speaking
    this.audioLevel = 0.0;
    this.smoothAudio = 0.0;
    this.time = 0.0;
    this.running = true;
    this.paused = false;
    this.lastTs = performance.now();
    this.rafId = null;

    this.gl = null;
    this.program = null;
    this.uniforms = {};
    this.ctx2d = null;

    this.initContext();

    document.addEventListener("visibilitychange", () => {
      if (document.hidden) {
        this.cancelLoop();
      } else if (!this.paused && this.running) {
        this.lastTs = performance.now();
        this.schedule();
      }
    });

    this.schedule();
  }

  initContext() {
    const opts = { alpha: true, premultipliedAlpha: false, antialias: true, powerPreference: "low-power" };
    const gl =
      this.canvas.getContext("webgl2", opts) ||
      this.canvas.getContext("webgl", opts);

    if (gl) {
      const vs = compileShader(gl, gl.VERTEX_SHADER, VERT_SRC);
      const fs = compileShader(gl, gl.FRAGMENT_SHADER, FRAG_SRC);
      if (vs && fs) {
        const prog = gl.createProgram();
        gl.attachShader(prog, vs);
        gl.attachShader(prog, fs);
        gl.linkProgram(prog);
        if (gl.getProgramParameter(prog, gl.LINK_STATUS)) {
          this.gl = gl;
          this.program = prog;
          gl.useProgram(prog);

          const buf = gl.createBuffer();
          gl.bindBuffer(gl.ARRAY_BUFFER, buf);
          gl.bufferData(
            gl.ARRAY_BUFFER,
            new Float32Array([-1, -1, 1, -1, -1, 1, -1, 1, 1, -1, 1, 1]),
            gl.STATIC_DRAW
          );
          const loc = gl.getAttribLocation(prog, "a_pos");
          gl.enableVertexAttribArray(loc);
          gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);

          this.uniforms = {
            res: gl.getUniformLocation(prog, "u_res"),
            time: gl.getUniformLocation(prog, "u_time"),
            modeMix: gl.getUniformLocation(prog, "u_modeMix"),
            audio: gl.getUniformLocation(prog, "u_audio"),
            stateKind: gl.getUniformLocation(prog, "u_stateKind"),
            isRibbon: gl.getUniformLocation(prog, "u_isRibbon"),
          };
          gl.enable(gl.BLEND);
          gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
          return;
        }
      }
    }

    // Fallback 2D context if WebGL unavailable
    this.ctx2d = this.canvas.getContext("2d");
  }

  /** mode: 'grain' | 'heatmap' ; stateKind: 'idle' | 'listening' | 'thinking' | 'speaking' */
  setVisualState(stateName) {
    if (stateName === "thinking") {
      this.targetModeMix = 1.0;
      this.stateKind = 0.0;
    } else if (stateName === "listening") {
      this.targetModeMix = 0.0;
      this.stateKind = 1.0;
    } else if (stateName === "speaking" || stateName === "result") {
      this.targetModeMix = 0.0;
      this.stateKind = 2.0;
    } else {
      this.targetModeMix = 0.0;
      this.stateKind = 0.0;
    }
  }

  setAudioLevel(level) {
    this.audioLevel = Math.max(0, Math.min(1, level));
  }

  pause() {
    this.paused = true;
    this.cancelLoop();
  }

  resume() {
    this.paused = false;
    this.lastTs = performance.now();
    if (!this.rafId && !document.hidden) {
      this.schedule();
    }
  }

  cancelLoop() {
    if (this.rafId !== null) {
      cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }
  }

  schedule() {
    if (this.paused || !this.running || document.hidden) return;
    this.rafId = requestAnimationFrame((now) => this.tick(now));
  }

  tick(now) {
    this.rafId = null;
    if (this.paused || !this.running || document.hidden) return;

    const minFrameMs = this.stateKind === 0 && this.targetModeMix < 0.1 ? 36 : 20; // ~28 FPS idle, ~50 FPS active
    const dtMs = now - this.lastTs;
    if (dtMs >= minFrameMs) {
      this.lastTs = now;
      const dt = Math.min(dtMs, 80) / 1000;
      this.smoothAudio += (this.audioLevel - this.smoothAudio) * 0.35;
      this.modeMix += (this.targetModeMix - this.modeMix) * Math.min(1, dt * 6.5);
      const speed = 0.85 + this.modeMix * 0.75 + this.smoothAudio * 1.4;
      this.time += dt * speed;
      this.render();
    }

    this.schedule();
  }

  render() {
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const cssW = this.canvas.clientWidth || (this.isRibbon ? 360 : 72);
    const cssH = this.canvas.clientHeight || (this.isRibbon ? 16 : 72);
    const pxW = Math.max(1, Math.round(cssW * dpr));
    const pxH = Math.max(1, Math.round(cssH * dpr));
    if (this.canvas.width !== pxW || this.canvas.height !== pxH) {
      this.canvas.width = pxW;
      this.canvas.height = pxH;
    }

    if (this.gl && this.program) {
      const gl = this.gl;
      gl.viewport(0, 0, pxW, pxH);
      gl.clearColor(0, 0, 0, 0);
      gl.clear(gl.COLOR_BUFFER_BIT);
      gl.useProgram(this.program);
      gl.uniform2f(this.uniforms.res, pxW, pxH);
      gl.uniform1f(this.uniforms.time, this.time);
      gl.uniform1f(this.uniforms.modeMix, this.modeMix);
      gl.uniform1f(this.uniforms.audio, this.smoothAudio);
      gl.uniform1f(this.uniforms.stateKind, this.stateKind);
      gl.uniform1f(this.uniforms.isRibbon, this.isRibbon ? 1.0 : 0.0);
      gl.drawArrays(gl.TRIANGLES, 0, 6);
    } else if (this.ctx2d) {
      this.renderFallback2d(this.ctx2d, cssW, cssH, dpr);
    }
  }

  renderFallback2d(ctx, w, h, dpr) {
    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.clearRect(0, 0, w, h);
    if (this.isRibbon) {
      const g = ctx.createLinearGradient(0, 0, w, 0);
      if (this.modeMix > 0.5) {
        g.addColorStop(0, "#1f3ca3");
        g.addColorStop(0.5, "#ffe77a");
        g.addColorStop(1, "#ff4d00");
      } else {
        g.addColorStop(0, "#7300ff");
        g.addColorStop(0.5, "#00bfff");
        g.addColorStop(1, "#eba8ff");
      }
      ctx.fillStyle = g;
      ctx.globalAlpha = 0.75;
      ctx.fillRect(0, 0, w, h);
      ctx.restore();
      return;
    }

    const cx = w / 2;
    const cy = h / 2;
    const r = Math.min(cx, cy) * (0.72 + this.smoothAudio * 0.12);
    const grad = ctx.createRadialGradient(cx, cy, r * 0.1, cx, cy, r);
    if (this.modeMix > 0.5) {
      grad.addColorStop(0, "#ffffff");
      grad.addColorStop(0.45, "#ffe77a");
      grad.addColorStop(0.8, "#ff4d00");
      grad.addColorStop(1, "rgba(31,60,163,0)");
    } else {
      grad.addColorStop(0, "#ffffff");
      grad.addColorStop(0.45, "#00bfff");
      grad.addColorStop(0.82, "#7300ff");
      grad.addColorStop(1, "rgba(43,0,255,0)");
    }
    ctx.fillStyle = grad;
    ctx.beginPath();
    ctx.arc(cx, cy, r, 0, Math.PI * 2);
    ctx.fill();
    ctx.restore();
  }
}

function compileShader(gl, type, src) {
  const s = gl.createShader(type);
  gl.shaderSource(s, src);
  gl.compileShader(s);
  if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) {
    gl.deleteShader(s);
    return null;
  }
  return s;
}
