// The sound of the hall, made here and not recorded: the hum of a warm supply, far down, and one slow tune in which
// each of the eight processors has a note. Where a processor runs is where its note comes from. When a server goes
// dark its two notes are missing for as long as home waits, and then they come from home: the tune does not stop.
import type { Scene, Sound } from './pings';

/** A minor chord with its ninth and eleventh, so that any of them sound well together, in any order. */
export const NOTES = [146.83, 174.61, 220, 261.63, 293.66, 329.63, 440, 523.25];
/** From which side each server is heard; home is in the middle. */
export const SIDE = [0, -0.7, 0.7, -0.3];
/** The tune: which processor sounds at each beat. Every one is in it, and some beats are silent. */
export const TUNE = [0, 4, null, 2, 6, null, 1, 5, null, 3, null, 7, 2, null, 4, null];
const BEAT = 0.62;

export const pitch = (note: number) => NOTES[note % 8]! * 2 ** Math.floor(note / 8);

export function open(): Sound {
  const air = new AudioContext();
  const out = air.createGain();
  out.gain.value = 0;
  out.gain.linearRampToValueAtTime(0.55, air.currentTime + 2.5);
  const press = air.createDynamicsCompressor();
  out.connect(press).connect(air.destination);

  // The hall itself: a long soft echo, from noise that dies away.
  const hall = air.createConvolver();
  const room = air.createBuffer(2, air.sampleRate * 3.2, air.sampleRate);
  for (let side = 0; side < 2; side++) {
    const data = room.getChannelData(side);
    for (let i = 0; i < data.length; i++) data[i] = (Math.random() * 2 - 1) * (1 - i / data.length) ** 3.2;
  }
  hall.buffer = room;
  const wet = air.createGain();
  wet.gain.value = 0.42;
  hall.connect(wet).connect(out);

  // The hum: mains, its octave, and a breath of the fifth that comes and goes.
  const hum = air.createGain();
  hum.gain.value = 0.05;
  const soft = air.createBiquadFilter();
  soft.type = 'lowpass';
  soft.frequency.value = 210;
  hum.connect(soft).connect(out);
  const hums = ([[73.42, 1], [73.6, 0.8], [146.83, 0.32], [110, 0.22]] as const).map(([hertz, loud]) => {
    const tone = air.createOscillator();
    const by = air.createGain();
    tone.type = hertz > 100 ? 'sine' : 'triangle';
    tone.frequency.value = hertz;
    by.gain.value = loud;
    tone.connect(by).connect(hum);
    tone.start();
    return tone;
  });

  let now: Scene = { runs: [0, 0, 1, 1, 2, 2, 3, 3], world: true };

  /** A glass that is touched: a tone, a little of what lies over it, and a long end. */
  const glass = (hertz: number, at: number, loud: number, side: number) => {
    const by = air.createGain();
    const pan = air.createStereoPanner();
    pan.pan.value = side;
    by.gain.setValueAtTime(0.0001, at);
    by.gain.exponentialRampToValueAtTime(loud, at + 0.02);
    by.gain.exponentialRampToValueAtTime(0.0001, at + 2.6);
    by.connect(pan);
    pan.connect(out);
    pan.connect(hall);
    for (const [times, part] of [[1, 1], [2.756, 0.09], [2, 0.16]] as const) {
      const tone = air.createOscillator();
      const some = air.createGain();
      tone.frequency.value = hertz * times;
      some.gain.setValueAtTime(part, at);
      some.gain.exponentialRampToValueAtTime(0.0001, at + 2.6 / times);
      tone.connect(some).connect(by);
      tone.start(at);
      tone.stop(at + 2.7);
    }
  };

  let beat = 0;
  let next = air.currentTime + 0.8;
  const timer = setInterval(() => {
    while (next < air.currentTime + 0.25) {
      const cpu = TUNE[beat % TUNE.length];
      const from = cpu == null ? null : now.runs[cpu];
      if (cpu != null && from != null) glass(NOTES[cpu]!, next + Math.random() * 0.025, beat % 8 ? 0.085 : 0.12, SIDE[from]!);
      beat++;
      next += BEAT;
    }
  }, 80);
  const hidden = () => void (document.hidden ? air.suspend() : air.resume());
  document.addEventListener('visibilitychange', hidden);

  return {
    ping: (note, softly = 1) => glass(pitch(note) * 2, air.currentTime, 0.05 * softly, ((note % 8) - 3.5) / 5),
    click(down) {
      // A relay: a short knock, lower when something is switched off.
      const at = air.currentTime;
      const tone = air.createOscillator();
      const by = air.createGain();
      tone.type = 'triangle';
      tone.frequency.setValueAtTime(down ? 190 : 320, at);
      tone.frequency.exponentialRampToValueAtTime(down ? 46 : 120, at + 0.13);
      by.gain.setValueAtTime(0.3, at);
      by.gain.exponentialRampToValueAtTime(0.0001, at + 0.22);
      tone.connect(by).connect(out);
      by.connect(hall);
      tone.start(at);
      tone.stop(at + 0.25);
    },
    scene(of) {
      now = of;
      // Without a home there is no hum either.
      hum.gain.linearRampToValueAtTime(of.runs.some((one) => one !== null) ? 0.05 : 0.0001, air.currentTime + 1.2);
    },
    stop() {
      clearInterval(timer);
      document.removeEventListener('visibilitychange', hidden);
      out.gain.cancelScheduledValues(air.currentTime);
      out.gain.setValueAtTime(out.gain.value, air.currentTime);
      out.gain.linearRampToValueAtTime(0, air.currentTime + 0.5);
      setTimeout(() => {
        hums.forEach((tone) => tone.stop());
        void air.close();
      }, 600);
    },
  };
}
