// Dual Voice Capture (Automatic VAD + Right-Shift Hold-to-Talk + Multi-band FFT + PCM WAV + Web Wake Fallback)
// + AiSpeechPlayer (WebAudio WAV Playback + 60fps AI Voice Reactivity for Orb & Bubble)

export class VoiceEngine {
  constructor({ onTranscript, onInterim, onAudioCaptured, onNoSpeech, onAudioFrame, onStateChange }) {
    this.onTranscript = onTranscript;
    this.onInterim = onInterim;
    this.onAudioCaptured = onAudioCaptured;
    this.onNoSpeech = onNoSpeech;
    this.onAudioFrame = onAudioFrame;
    this.onStateChange = onStateChange;

    this.capturing = false;
    this.pttMode = false;
    this.audioCtx = null;
    this.mediaStream = null;
    this.processor = null;
    this.analyser = null;
    this.rafId = null;
    this.recognition = null;
    this.latestTranscript = "";
    this.pcmChunks = [];
    this.sampleRate = 16000;
    this.heardSpeech = false;
    this.lastSpeechTs = 0;
    this.startedTs = 0;
    this.noiseFloor = 0.014;
    this.committed = false;

    this.wakeRecognition = null;
    this.wakeActive = false;
  }

  async startCapture({ pttMode = false } = {}) {
    if (this.capturing) {
      if (pttMode) this.pttMode = true;
      return true;
    }

    this.capturing = true;
    this.pttMode = pttMode;
    this.committed = false;
    this.latestTranscript = "";
    this.pcmChunks = [];
    this.heardSpeech = false;
    this.startedTs = performance.now();
    this.lastSpeechTs = this.startedTs;
    this.noiseFloor = 0.015;

    this.onStateChange(true, pttMode ? "Hold Right Shift · Listening" : "Listening");

    try {
      const stream = await navigator.mediaDevices.getUserMedia({
        audio: {
          echoCancellation: true,
          noiseSuppression: true,
          autoGainControl: true,
          channelCount: 1,
        },
      });

      if (!this.capturing) {
        stream.getTracks().forEach((t) => t.stop());
        return false;
      }

      this.mediaStream = stream;
      const AudioContextCls = window.AudioContext || window.webkitAudioContext;
      this.audioCtx = new AudioContextCls();
      if (this.audioCtx.state === "suspended") {
        await this.audioCtx.resume();
      }
      this.sampleRate = this.audioCtx.sampleRate || 44100;

      const source = this.audioCtx.createMediaStreamSource(stream);
      this.analyser = this.audioCtx.createAnalyser();
      this.analyser.fftSize = 128;
      this.analyser.smoothingTimeConstant = 0.65;
      source.connect(this.analyser);

      // Lightweight mono PCM capture node
      this.processor = this.audioCtx.createScriptProcessor(2048, 1, 1);
      source.connect(this.processor);
      this.processor.connect(this.audioCtx.destination);
      this.processor.onaudioprocess = (ev) => {
        if (!this.capturing) return;
        const ch = ev.inputBuffer.getChannelData(0);
        this.pcmChunks.push(new Float32Array(ch));
      };

      this.startSpeechRecognitionParallel();
      this.startMeterLoop();
      return true;
    } catch (err) {
      this.cleanup();
      this.onStateChange(false, "Microphone permission required");
      return false;
    }
  }

  startSpeechRecognitionParallel() {
    const SpeechRec = window.SpeechRecognition || window.webkitSpeechRecognition;
    if (!SpeechRec) return;

    try {
      const rec = new SpeechRec();
      rec.continuous = true;
      rec.interimResults = true;
      rec.lang = "sv-SE";

      rec.onresult = (event) => {
        let full = "";
        for (let i = 0; i < event.results.length; i++) {
          full += event.results[i][0].transcript + " ";
        }
        const cleaned = full.trim();
        if (cleaned) {
          this.latestTranscript = cleaned;
          this.heardSpeech = true;
          this.lastSpeechTs = performance.now();
          this.onInterim(cleaned);
        }
      };

      rec.onerror = () => {};
      rec.onend = () => {};
      rec.start();
      this.recognition = rec;
    } catch (_) {
      this.recognition = null;
    }
  }

  startMeterLoop() {
    const freqData = new Uint8Array(this.analyser.frequencyBinCount);
    const timeData = new Uint8Array(this.analyser.fftSize);

    const tick = () => {
      if (!this.capturing || !this.analyser) return;

      this.analyser.getByteTimeDomainData(timeData);
      this.analyser.getByteFrequencyData(freqData);

      let sum = 0;
      for (let i = 0; i < timeData.length; i++) {
        const v = (timeData[i] - 128) / 128;
        sum += v * v;
      }
      const rms = Math.sqrt(sum / timeData.length);
      const level = Math.min(1, rms * 5.2);

      // Extract 16 normalized spectrum bands for organic voice wave
      const bands = [];
      const stride = Math.max(1, Math.floor(freqData.length / 16));
      for (let b = 0; b < 16; b++) {
        bands.push((freqData[b * stride] || 0) / 255);
      }
      this.onAudioFrame(level, bands);

      // Automatic Voice Activity Detection (VAD)
      const now = performance.now();
      const elapsed = now - this.startedTs;

      if (!this.heardSpeech && elapsed < 900) {
        this.noiseFloor = this.noiseFloor * 0.88 + rms * 0.12;
      }
      const speechThresh = Math.max(0.022, this.noiseFloor * 2.4);
      if (rms > speechThresh) {
        this.heardSpeech = true;
        this.lastSpeechTs = now;
      }

      if (!this.pttMode) {
        if (this.heardSpeech && now - this.lastSpeechTs > 1100 && elapsed > 900) {
          this.commitNow();
          return;
        }
        if (!this.heardSpeech && elapsed > 5500) {
          this.cancel();
          this.onNoSpeech();
          return;
        }
        if (elapsed > 12000) {
          this.commitNow();
          return;
        }
      } else if (elapsed > 22000) {
        this.commitNow();
        return;
      }

      this.rafId = requestAnimationFrame(tick);
    };

    this.rafId = requestAnimationFrame(tick);
  }

  commitNow() {
    if (!this.capturing || this.committed) return;
    this.committed = true;

    const transcript = this.latestTranscript.trim();
    const hadAudio = this.heardSpeech;
    const wavBase64 = encodeWav16kBase64(this.pcmChunks, this.sampleRate);

    this.cleanup();
    this.onStateChange(false, "Thinking");

    if (transcript.length >= 2) {
      this.onTranscript(transcript);
    } else if (hadAudio && wavBase64.length > 100) {
      this.onAudioCaptured(wavBase64);
    } else {
      this.onNoSpeech();
    }
  }

  cancel() {
    this.committed = true;
    this.cleanup();
    this.onStateChange(false, "Idle");
  }

  cleanup() {
    this.capturing = false;
    this.pttMode = false;
    if (this.rafId) {
      cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }
    this.onAudioFrame(0, new Array(16).fill(0));
    if (this.recognition) {
      try {
        this.recognition.stop();
      } catch (_) {}
      this.recognition = null;
    }
    if (this.processor) {
      try {
        this.processor.disconnect();
      } catch (_) {}
      this.processor = null;
    }
    if (this.mediaStream) {
      this.mediaStream.getTracks().forEach((t) => t.stop());
      this.mediaStream = null;
    }
    if (this.audioCtx) {
      this.audioCtx.close().catch(() => {});
      this.audioCtx = null;
    }
    this.analyser = null;
    this.pcmChunks = [];
  }

  // Fallback passive WebView wake-word watcher (useful on Windows Edge WebView2)
  startWebWakeListener(assistantName, onWake) {
    this.stopWebWakeListener();
    const SpeechRec = window.SpeechRecognition || window.webkitSpeechRecognition;
    if (!SpeechRec || !assistantName) return;

    const target = assistantName.trim().toLowerCase();
    const prefixes = [`hej ${target}`, `hey ${target}`, `hallå ${target}`, `ok ${target}`];
    this.wakeActive = true;

    const launch = () => {
      if (!this.wakeActive || this.capturing) return;
      try {
        const rec = new SpeechRec();
        rec.continuous = true;
        rec.interimResults = true;
        rec.lang = "sv-SE";

        rec.onresult = (event) => {
          for (let i = event.resultIndex; i < event.results.length; i++) {
            const raw = event.results[i][0].transcript;
            const low = raw.toLowerCase();
            for (const p of prefixes) {
              const idx = low.indexOf(p);
              if (idx !== -1) {
                const tail = raw.slice(idx + p.length).replace(/^[,.:;\-!?\s]+/, "").trim();
                this.stopWebWakeListener();
                onWake(tail);
                return;
              }
            }
          }
        };
        rec.onerror = () => {};
        rec.onend = () => {
          if (this.wakeActive && !this.capturing) {
            setTimeout(launch, 400);
          }
        };
        rec.start();
        this.wakeRecognition = rec;
      } catch (_) {}
    };

    launch();
  }

  stopWebWakeListener() {
    this.wakeActive = false;
    if (this.wakeRecognition) {
      try {
        this.wakeRecognition.stop();
      } catch (_) {}
      this.wakeRecognition = null;
    }
  }
}

export class AiSpeechPlayer {
  constructor({ onStart, onFrame, onEnd }) {
    this.onStart = onStart;
    this.onFrame = onFrame;
    this.onEnd = onEnd;
    this.audioCtx = null;
    this.source = null;
    this.analyser = null;
    this.rafId = null;
    this.playing = false;
  }

  async playWavBase64(base64Str) {
    this.stop();
    if (!base64Str || base64Str.length < 44) {
      this.onEnd();
      return;
    }

    try {
      const binStr = atob(base64Str);
      const bytes = new Uint8Array(binStr.length);
      for (let i = 0; i < binStr.length; i++) {
        bytes[i] = binStr.charCodeAt(i);
      }

      const AudioContextCls = window.AudioContext || window.webkitAudioContext;
      this.audioCtx = new AudioContextCls();
      if (this.audioCtx.state === "suspended") {
        await this.audioCtx.resume();
      }

      const audioBuffer = await this.audioCtx.decodeAudioData(bytes.buffer.slice(0));
      this.source = this.audioCtx.createBufferSource();
      this.source.buffer = audioBuffer;

      this.analyser = this.audioCtx.createAnalyser();
      this.analyser.fftSize = 128;
      this.analyser.smoothingTimeConstant = 0.62;

      this.source.connect(this.analyser);
      this.analyser.connect(this.audioCtx.destination);

      this.playing = true;
      this.onStart();

      const freqData = new Uint8Array(this.analyser.frequencyBinCount);
      const timeData = new Uint8Array(this.analyser.fftSize);

      const tick = () => {
        if (!this.playing || !this.analyser) return;
        this.analyser.getByteTimeDomainData(timeData);
        this.analyser.getByteFrequencyData(freqData);
        let sum = 0;
        for (let i = 0; i < timeData.length; i++) {
          const v = (timeData[i] - 128) / 128;
          sum += v * v;
        }
        const rms = Math.sqrt(sum / timeData.length);
        const level = Math.min(1, rms * 4.8);
        const bands = [];
        const stride = Math.max(1, Math.floor(freqData.length / 16));
        for (let b = 0; b < 16; b++) {
          bands.push((freqData[b * stride] || 0) / 255);
        }
        this.onFrame(level, bands);
        this.rafId = requestAnimationFrame(tick);
      };

      this.source.onended = () => {
        const wasPlaying = this.playing;
        this.stop();
        if (wasPlaying) this.onEnd();
      };

      this.source.start(0);
      this.rafId = requestAnimationFrame(tick);
    } catch (_) {
      this.stop();
      this.onEnd();
    }
  }

  stop() {
    const wasPlaying = this.playing;
    this.playing = false;
    if (this.rafId) {
      cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }
    this.onFrame(0, new Array(16).fill(0));
    if (this.source) {
      try {
        this.source.onended = null;
        this.source.stop();
      } catch (_) {}
      this.source = null;
    }
    if (this.audioCtx) {
      this.audioCtx.close().catch(() => {});
      this.audioCtx = null;
    }
    this.analyser = null;
    return wasPlaying;
  }
}

function encodeWav16kBase64(chunks, srcSampleRate) {
  let totalLen = 0;
  for (const c of chunks) totalLen += c.length;
  if (totalLen === 0) return "";

  const merged = new Float32Array(totalLen);
  let offset = 0;
  for (const c of chunks) {
    merged.set(c, offset);
    offset += c.length;
  }

  // Downsample to 16kHz mono for fast Gemini upload
  const targetRate = 16000;
  const ratio = srcSampleRate / targetRate;
  const outLen = Math.max(1, Math.floor(totalLen / ratio));
  const buffer = new ArrayBuffer(44 + outLen * 2);
  const view = new DataView(buffer);

  writeAscii(view, 0, "RIFF");
  view.setUint32(4, 36 + outLen * 2, true);
  writeAscii(view, 8, "WAVE");
  writeAscii(view, 12, "fmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, targetRate, true);
  view.setUint32(28, targetRate * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  writeAscii(view, 36, "data");
  view.setUint32(40, outLen * 2, true);

  let pos = 44;
  for (let i = 0; i < outLen; i++) {
    const srcIdx = Math.min(totalLen - 1, Math.floor(i * ratio));
    const sample = Math.max(-1, Math.min(1, merged[srcIdx]));
    view.setInt16(pos, sample < 0 ? sample * 0x8000 : sample * 0x7fff, true);
    pos += 2;
  }

  const bytes = new Uint8Array(buffer);
  let bin = "";
  const chunkSize = 0x8000;
  for (let i = 0; i < bytes.length; i += chunkSize) {
    bin += String.fromCharCode.apply(null, bytes.subarray(i, i + chunkSize));
  }
  return btoa(bin);
}

function writeAscii(view, offset, str) {
  for (let i = 0; i < str.length; i++) {
    view.setUint8(offset + i, str.charCodeAt(i));
  }
}
