// Skydive Voice Controller (Cmd+D instant toggle between Voice & Typing)
// Uses WebKit SpeechRecognition if available + WebAudio RMS meter for live Arc Reactor reactivity.

export class VoiceController {
  constructor({ onTranscript, onInterim, onStateChange, onAudioLevel }) {
    this.onTranscript = onTranscript;
    this.onInterim = onInterim;
    this.onStateChange = onStateChange;
    this.onAudioLevel = onAudioLevel;

    this.listening = false;
    this.recognition = null;
    this.audioCtx = null;
    this.mediaStream = null;
    this.meterRaf = null;

    const SpeechRec = window.SpeechRecognition || window.webkitSpeechRecognition;
    if (SpeechRec) {
      const rec = new SpeechRec();
      rec.continuous = false;
      rec.interimResults = true;
      rec.lang = "en-US";

      rec.onstart = () => {
        this.listening = true;
        this.onStateChange(true, "Listening… Speak your command");
      };

      rec.onresult = (event) => {
        let interim = "";
        let finalTranscript = "";
        for (let i = event.resultIndex; i < event.results.length; i++) {
          const txt = event.results[i][0].transcript;
          if (event.results[i].isFinal) {
            finalTranscript += txt;
          } else {
            interim += txt;
          }
        }
        if (interim) this.onInterim(interim);
        if (finalTranscript.trim()) {
          this.stop();
          this.onTranscript(finalTranscript.trim());
        }
      };

      rec.onerror = (e) => {
        this.stopMeter();
        this.listening = false;
        this.onStateChange(false, e.error === "not-allowed" ? "Mic permission needed" : "Voice standby");
      };

      rec.onend = () => {
        this.stopMeter();
        this.listening = false;
        this.onStateChange(false, "Voice standby");
      };

      this.recognition = rec;
    }
  }

  get isSupported() {
    return Boolean(this.recognition);
  }

  async toggle() {
    if (this.listening) {
      this.stop();
      return false;
    }
    return this.start();
  }

  async start() {
    if (!this.recognition) {
      const isWin = /Win/i.test(navigator.userAgent || navigator.platform || "");
      this.onStateChange(
        false,
        isWin
          ? "Tip: Press Win+H for Windows Voice Typing or type directly in the bubble."
          : "Tip: Use macOS Dictation (Fn Fn) or type directly — SpeechRecognition unavailable in this WebView."
      );
      return false;
    }

    try {
      this.recognition.start();
      this.startMeter().catch(() => {});
      return true;
    } catch (_) {
      return false;
    }
  }

  stop() {
    this.stopMeter();
    if (this.recognition && this.listening) {
      try {
        this.recognition.stop();
      } catch (_) {}
    }
    this.listening = false;
    this.onStateChange(false, "Voice standby");
  }

  async startMeter() {
    if (!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia) return;
    this.mediaStream = await navigator.mediaDevices.getUserMedia({ audio: true });
    const AudioContextCls = window.AudioContext || window.webkitAudioContext;
    this.audioCtx = new AudioContextCls();
    const source = this.audioCtx.createMediaStreamSource(this.mediaStream);
    const analyser = this.audioCtx.createAnalyser();
    analyser.fftSize = 256;
    source.connect(analyser);
    const data = new Uint8Array(analyser.frequencyBinCount);

    const tick = () => {
      if (!this.listening) return;
      analyser.getByteTimeDomainData(data);
      let sum = 0;
      for (let i = 0; i < data.length; i++) {
        const v = (data[i] - 128) / 128;
        sum += v * v;
      }
      const rms = Math.sqrt(sum / data.length);
      this.onAudioLevel(Math.min(1, rms * 4.5));
      this.meterRaf = requestAnimationFrame(tick);
    };
    tick();
  }

  stopMeter() {
    if (this.meterRaf) cancelAnimationFrame(this.meterRaf);
    this.meterRaf = null;
    this.onAudioLevel(0);
    if (this.mediaStream) {
      this.mediaStream.getTracks().forEach((t) => t.stop());
      this.mediaStream = null;
    }
    if (this.audioCtx) {
      this.audioCtx.close().catch(() => {});
      this.audioCtx = null;
    }
  }
}
