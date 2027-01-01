import { useEffect, useRef } from 'react';

import './backdrop.css';

const PAINT = /* glsl */ `
precision mediump float; uniform vec2 uSize; uniform vec2 uHand; uniform float uTime; uniform float uWarm; uniform float uDown;
float hash(vec2 p) { p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }
float noise(vec2 p) { vec2 i = floor(p); vec2 f = fract(p); f = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), f.x), f.y); }
float smoke(vec2 p) { return 0.55 * noise(p) + 0.3 * noise(p * 2.1 + 4.7) + 0.15 * noise(p * 4.3 + 9.2); }
float two(vec2 a) { a = floor(a); return fract(a.x / 2.0 + a.y * a.y * 0.75); }
void main() {
  vec2 cell = floor(gl_FragCoord.xy);
  float b = two(0.25 * cell) * 0.0625 + two(0.5 * cell) * 0.25 + two(cell);
  vec2 p = cell / uSize.y; vec2 h = uHand / uSize.y - p;
  vec2 q = vec2(p.x, p.y - uDown) * 2.3;
  float s = smoke(q + 1.7 * vec2(smoke(q + uTime * 0.05), smoke(q + 7.1 - uTime * 0.04)));
  float wisp = smoothstep(0.42, 0.86, s);
  float light = 0.21 * wisp + uWarm * exp(-dot(h, h) * 7.0) * (0.16 + 0.55 * wisp);
  float i = floor(light * 3.0 + b);
  vec3 c = i < 1.0 ? vec3(0.043, 0.039, 0.035) : i < 2.0 ? vec3(0.145, 0.08, 0.035) : vec3(0.36, 0.17, 0.04);
  gl_FragColor = vec4(c, 1.0);
}`;

/** What is behind all dark sections: the same smoke as in the hall, in the same dots, and the hand brings a light to it.
 *  One small canvas that stays where it is, drawn twenty times a second, and not at all while the hall covers it. */
export function Backdrop() {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const canvas = ref.current!;
    const gl = canvas.getContext('webgl', { antialias: false, powerPreference: 'low-power' });
    if (!gl) return;
    const program = gl.createProgram()!;
    for (const [type, source] of [
      [gl.VERTEX_SHADER, 'attribute vec2 a; void main() { gl_Position = vec4(a, 0.0, 1.0); }'],
      [gl.FRAGMENT_SHADER, PAINT],
    ] as const) {
      const shader = gl.createShader(type)!;
      gl.shaderSource(shader, source);
      gl.compileShader(shader);
      gl.attachShader(program, shader);
    }
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return;
    gl.useProgram(program);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0);
    gl.bindAttribLocation(program, 0, 'a');
    gl.vertexAttribPointer(gl.getAttribLocation(program, 'a'), 2, gl.FLOAT, false, 0, 0);
    const at = Object.fromEntries(['uSize', 'uHand', 'uTime', 'uWarm', 'uDown'].map((name) => [name, gl.getUniformLocation(program, name)]));
    const DOT = 3;
    const size = () => {
      canvas.width = Math.ceil(innerWidth / DOT);
      canvas.height = Math.ceil(innerHeight / DOT);
      gl.viewport(0, 0, canvas.width, canvas.height);
      gl.uniform2f(at.uSize!, canvas.width, canvas.height);
    };
    const hand = { x: innerWidth * 0.7, y: innerHeight * 0.5, tx: innerWidth * 0.7, ty: innerHeight * 0.5, warm: 0, wants: 0 };
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
    let raf = 0;
    let last = 0;
    // While the hall is the whole of the window nothing of this is seen.
    let isCovered = false;
    const looks = () => {
      const hall = document.querySelector('.acts[data-shown="live"]');
      isCovered = !!hall && hall.getBoundingClientRect().bottom > innerHeight;
    };
    const covers = setInterval(looks, 250);
    const draw = (now: number) => {
      hand.x += (hand.tx - hand.x) * 0.3;
      hand.y += (hand.ty - hand.y) * 0.3;
      hand.warm += (hand.wants - hand.warm) * 0.12;
      gl.uniform2f(at.uHand!, hand.x / DOT, canvas.height - hand.y / DOT);
      gl.uniform1f(at.uTime!, still ? 40 : now / 1000);
      gl.uniform1f(at.uWarm!, hand.warm);
      // It goes up with the page, but slower: it is far behind it.
      gl.uniform1f(at.uDown!, (scrollY * 0.35) / innerHeight);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    };
    const loop = (now: number) => {
      raf = requestAnimationFrame(loop);
      if (now - last < 32) return;
      last = now;
      if (isCovered) return;
      draw(now);
    };
    size();
    draw(0);
    addEventListener('resize', size);
    const move = (event: PointerEvent) => Object.assign(hand, { tx: event.clientX, ty: event.clientY, wants: event.pointerType === 'mouse' ? 1 : 0 });
    if (!still) {
      addEventListener('pointermove', move, { passive: true });
      raf = requestAnimationFrame(loop);
    }
    return () => {
      clearInterval(covers);
      cancelAnimationFrame(raf);
      removeEventListener('resize', size);
      removeEventListener('pointermove', move);
    };
  }, []);
  return <canvas className="backdrop" ref={ref} aria-hidden />;
}
