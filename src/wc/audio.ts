// Ported verbatim from World Clock Widget (src/renderer/src/lib/audio.ts).
// Локальный звуковой движок на Web Audio API: всё синтезируется на лету, без файлов и сети.
//  - сигналы конца этапа: мягкий гонг, колокольчик
//  - фон: белый / розовый / коричневый шум, дождь, тиканье механических часов

export type AmbientKind = 'off' | 'white' | 'pink' | 'brown' | 'rain' | 'tick'

class SoundEngine {
  private ctx: AudioContext | null = null
  private ambientGain: GainNode | null = null
  private ambientNodes: AudioNode[] = []
  private ambientKind: AmbientKind = 'off'
  private tickTimer: ReturnType<typeof setInterval> | null = null
  private rainTimer: ReturnType<typeof setInterval> | null = null

  private ac(): AudioContext {
    if (!this.ctx) this.ctx = new AudioContext()
    if (this.ctx.state === 'suspended') void this.ctx.resume()
    return this.ctx
  }

  // ---------------------------------------------------------------- сигналы
  /** Синтез удара: набор синусоид с экспоненциальным затуханием */
  private strike(partials: { f: number; g: number; d: number }[], volume: number, at = 0): void {
    const ctx = this.ac()
    const t0 = ctx.currentTime + at
    const out = ctx.createGain()
    out.gain.value = volume
    out.connect(ctx.destination)
    for (const p of partials) {
      const osc = ctx.createOscillator()
      const g = ctx.createGain()
      osc.type = 'sine'
      osc.frequency.setValueAtTime(p.f, t0)
      // лёгкое «оседание» тона, как у металлической тарелки
      osc.frequency.exponentialRampToValueAtTime(p.f * 0.995, t0 + p.d)
      g.gain.setValueAtTime(0.0001, t0)
      g.gain.exponentialRampToValueAtTime(p.g, t0 + 0.015)
      g.gain.exponentialRampToValueAtTime(0.0001, t0 + p.d)
      osc.connect(g).connect(out)
      osc.start(t0)
      osc.stop(t0 + p.d + 0.05)
    }
  }

  chime(kind: string, volume01: number): void {
    const v = Math.max(0, Math.min(1, volume01)) * 0.5
    if (v <= 0) return
    if (kind === 'gong') {
      this.strike(
        [
          { f: 110, g: 0.9, d: 4.5 },
          { f: 110 * 2.76, g: 0.35, d: 3 },
          { f: 110 * 5.4, g: 0.15, d: 1.8 },
          { f: 110 * 8.93, g: 0.06, d: 1 }
        ],
        v
      )
    } else if (kind === 'bell') {
      const bell = [
        { f: 1046.5, g: 0.6, d: 1.6 },
        { f: 2093, g: 0.25, d: 1.1 },
        { f: 3136, g: 0.1, d: 0.7 }
      ]
      this.strike(bell, v)
      this.strike(bell.map((p) => ({ ...p, f: p.f * 0.75 })), v, 0.35)
    }
  }

  // ---------------------------------------------------------------- фоновый шум
  private noiseBuffer(kind: 'white' | 'pink' | 'brown'): AudioBuffer {
    const ctx = this.ac()
    const len = ctx.sampleRate * 4
    const buf = ctx.createBuffer(1, len, ctx.sampleRate)
    const d = buf.getChannelData(0)
    let b0 = 0, b1 = 0, b2 = 0, b3 = 0, b4 = 0, b5 = 0, b6 = 0, last = 0
    for (let i = 0; i < len; i++) {
      const w = Math.random() * 2 - 1
      if (kind === 'white') d[i] = w * 0.35
      else if (kind === 'pink') {
        // фильтр Пола Келлета
        b0 = 0.99886 * b0 + w * 0.0555179
        b1 = 0.99332 * b1 + w * 0.0750759
        b2 = 0.969 * b2 + w * 0.153852
        b3 = 0.8665 * b3 + w * 0.3104856
        b4 = 0.55 * b4 + w * 0.5329522
        b5 = -0.7616 * b5 - w * 0.016898
        d[i] = (b0 + b1 + b2 + b3 + b4 + b5 + b6 + w * 0.5362) * 0.11
        b6 = w * 0.115926
      } else {
        last = (last + 0.02 * w) / 1.02
        d[i] = last * 3.2
      }
    }
    return buf
  }

  private loop(buf: AudioBuffer, dest: AudioNode): AudioBufferSourceNode {
    const src = this.ac().createBufferSource()
    src.buffer = buf
    src.loop = true
    src.connect(dest)
    src.start()
    return src
  }

  /** Короткий щелчок (тиканье часов, капли дождя) */
  private click(freq: number, gain: number, dur: number): void {
    const ctx = this.ac()
    if (!this.ambientGain) return
    const t = ctx.currentTime
    const len = Math.max(1, Math.floor(ctx.sampleRate * dur))
    const buf = ctx.createBuffer(1, len, ctx.sampleRate)
    const d = buf.getChannelData(0)
    for (let i = 0; i < len; i++) d[i] = (Math.random() * 2 - 1) * Math.pow(1 - i / len, 3)
    const src = ctx.createBufferSource()
    src.buffer = buf
    const bp = ctx.createBiquadFilter()
    bp.type = 'bandpass'
    bp.frequency.value = freq
    bp.Q.value = 8
    const g = ctx.createGain()
    g.gain.value = gain
    src.connect(bp).connect(g).connect(this.ambientGain)
    src.start(t)
  }

  private stopAmbientNodes(): void {
    for (const n of this.ambientNodes) {
      try {
        ;(n as AudioScheduledSourceNode).stop?.()
      } catch {
        /* уже остановлен */
      }
      n.disconnect()
    }
    this.ambientNodes = []
    if (this.tickTimer) clearInterval(this.tickTimer)
    if (this.rainTimer) clearInterval(this.rainTimer)
    this.tickTimer = this.rainTimer = null
  }

  setAmbient(kind: AmbientKind, volume01: number): void {
    const vol = Math.max(0, Math.min(1, volume01))
    if (kind === 'off' || vol === 0) {
      if (this.ambientKind !== 'off' && this.ambientGain && this.ctx) {
        // плавное затухание
        const g = this.ambientGain
        g.gain.setTargetAtTime(0, this.ctx.currentTime, 0.3)
        setTimeout(() => {
          if (this.ambientKind === 'off') this.stopAmbientNodes()
        }, 1500)
      }
      this.ambientKind = 'off'
      return
    }
    const ctx = this.ac()
    if (!this.ambientGain) {
      this.ambientGain = ctx.createGain()
      this.ambientGain.gain.value = 0
      this.ambientGain.connect(ctx.destination)
    }
    this.ambientGain.gain.setTargetAtTime(vol * 0.6, ctx.currentTime, 0.4)
    if (kind === this.ambientKind) return
    this.stopAmbientNodes()
    this.ambientKind = kind
    const out = this.ambientGain
    if (kind === 'white' || kind === 'pink' || kind === 'brown') {
      this.ambientNodes.push(this.loop(this.noiseBuffer(kind), out))
    } else if (kind === 'rain') {
      // шелест: розовый шум через полосовой фильтр + случайные капли
      const lp = ctx.createBiquadFilter()
      lp.type = 'lowpass'
      lp.frequency.value = 2600
      const hp = ctx.createBiquadFilter()
      hp.type = 'highpass'
      hp.frequency.value = 400
      lp.connect(hp).connect(out)
      this.ambientNodes.push(this.loop(this.noiseBuffer('pink'), lp), lp, hp)
      this.rainTimer = setInterval(() => {
        for (let i = 0; i < 3; i++) if (Math.random() < 0.6) setTimeout(() => this.click(1800 + Math.random() * 3000, 0.25 + Math.random() * 0.4, 0.012), Math.random() * 120)
      }, 120)
    } else if (kind === 'tick') {
      let tock = false
      this.tickTimer = setInterval(() => {
        this.click(tock ? 2200 : 3000, 1.1, 0.018)
        tock = !tock
      }, 1000)
    }
  }
}

export const sound = new SoundEngine()
