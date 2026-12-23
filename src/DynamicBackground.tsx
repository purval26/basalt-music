import { useEffect, useRef, useState } from "react";
import { publishArtworkPalette } from "./artworkPalette";

type DynamicBackgroundProps = {
  artworkUrl?: string | null;
  playing?: boolean;
  /** "fullscreen" for Now Playing sheet (rich saturation/motion), "ambient" for main shell */
  variant?: "fullscreen" | "ambient";
  className?: string;
};

const BLUR_TEX_SIZE = 128;
const TRANSITION_MS = 1000;
const DEFAULT_PALETTE = ["#2b1b54", "#ee4054", "#1d2671", "#c33764"] as const;

const VERTEX_SHADER_SRC = `#version 300 es
in vec2 aPos;
out vec2 vTexCoord;
void main() {
  vTexCoord = aPos * 0.5 + 0.5;
  gl_Position = vec4(aPos, 0.0, 1.0);
}
`;

// Direct WebGL2 port of reference-android's FLUID_WARP_FUSED_AGSL (FluidWarpBackground.kt)
const FRAGMENT_SHADER_SRC = `#version 300 es
precision highp float;

in vec2 vTexCoord;
out vec4 fragColor;

uniform vec2 uResolution;
uniform float uTime;
uniform float uBlend;
uniform float uIntensity;
uniform float uSaturation;
uniform float uDithering;
uniform float uScale;
uniform sampler2D texCur;
uniform sampler2D texNext;

vec3 mod289v3(vec3 x) { return x - floor(x * (1.0 / 289.0)) * 289.0; }
vec2 mod289v2(vec2 x) { return x - floor(x * (1.0 / 289.0)) * 289.0; }
vec3 permute(vec3 x) { return mod289v3(((x * 34.0) + 1.0) * x); }

float snoise(vec2 v) {
  const vec4 C = vec4(0.211324865405187, 0.366025403784439,
                      -0.577350269189626, 0.024390243902439);
  vec2 i  = floor(v + dot(v, C.yy));
  vec2 x0 = v - i + dot(i, C.xx);
  vec2 i1 = (x0.x > x0.y) ? vec2(1.0, 0.0) : vec2(0.0, 1.0);
  vec4 x12 = x0.xyxy + C.xxzz;
  x12.xy -= i1;
  i = mod289v2(i);
  vec3 p = permute(permute(i.y + vec3(0.0, i1.y, 1.0)) + i.x + vec3(0.0, i1.x, 1.0));
  vec3 m = max(0.5 - vec3(dot(x0, x0), dot(x12.xy, x12.xy), dot(x12.zw, x12.zw)), 0.0);
  m = m * m;
  m = m * m;
  vec3 x = 2.0 * fract(p * C.www) - 1.0;
  vec3 h = abs(x) - 0.5;
  vec3 ox = floor(x + 0.5);
  vec3 a0 = x - ox;
  m *= 1.79284291400159 - 0.85373472095314 * (a0 * a0 + h * h);
  vec3 g;
  g.x = a0.x * x0.x + h.x * x0.y;
  g.y = a0.y * x12.x + h.y * x12.y;
  g.z = a0.z * x12.z + h.z * x12.w;
  return 130.0 * dot(m, g);
}

float hash(vec3 p) {
  p = fract(p * 0.1031);
  p += dot(p, p.zyx + 31.32);
  return fract((p.x + p.y) * p.z);
}

void main() {
  vec2 uv = clamp((vTexCoord - 0.5) / uScale + 0.5, 0.0, 1.0);
  // Flip Y for HTML canvas texture orientation
  vec2 sampleUv = vec2(uv.x, 1.0 - uv.y);

  // Domain warp pass matching FluidWarpBackground.kt
  float t = uTime * 0.05;
  vec2 center = sampleUv - 0.5;
  float centerWeight = 1.0 - smoothstep(0.0, 0.7, length(center));
  float n1 = snoise(sampleUv * 0.35 + vec2(t, t * 0.7));
  float n2 = snoise(sampleUv * 0.35 + vec2(-t * 0.8, t * 0.5) + vec2(50.0, 50.0));
  float n3 = snoise(sampleUv * 0.9 + vec2(t * 1.2, -t) + vec2(100.0, 0.0));
  float n4 = snoise(sampleUv * 0.9 + vec2(-t, t * 1.1) + vec2(0.0, 100.0));
  vec2 warp = vec2(n1 * 0.65 + n3 * 0.35, n2 * 0.65 + n4 * 0.35) * centerWeight;
  vec2 warpedUV = clamp(sampleUv + warp * uIntensity, 0.0, 1.0);

  vec4 c1 = texture(texCur, warpedUV);
  vec4 c2 = texture(texNext, warpedUV);
  vec4 color = mix(c1, c2, uBlend);

  // Output pass: vignette, Rec.601 saturation, dithering
  vec2 vc = vTexCoord - 0.5;
  float vignette = 1.0 - dot(vc, vc) * 0.3;
  color.rgb *= vignette;
  float gray = dot(color.rgb, vec3(0.299, 0.587, 0.114));
  color.rgb = mix(vec3(gray), color.rgb, uSaturation);
  vec2 pixelPos = floor(vTexCoord * uResolution);
  float noise = hash(vec3(pixelPos, floor(uTime * 60.0)));
  color.rgb += vec3((noise - 0.5) * uDithering);
  color.rgb = clamp(color.rgb, 0.0, 1.0);

  // Fluid post-processing: CSS filter saturate(2.5) brightness(0.65) equivalent
  float cssGray = dot(color.rgb, vec3(0.213, 0.715, 0.072));
  color.rgb = mix(vec3(cssGray), color.rgb, 2.5);
  color.rgb = clamp(color.rgb, 0.0, 1.0);
  color.rgb *= 0.65;

  fragColor = vec4(color.rgb, 1.0);
}
`;

function buildDefaultPaletteCanvas(): HTMLCanvasElement {
  const canvas = document.createElement("canvas");
  canvas.width = BLUR_TEX_SIZE;
  canvas.height = BLUR_TEX_SIZE;
  const ctx = canvas.getContext("2d");
  if (!ctx) return canvas;

  ctx.fillStyle = "#0e0a1a";
  ctx.fillRect(0, 0, BLUR_TEX_SIZE, BLUR_TEX_SIZE);

  const blobs = [
    { x: 0.25, y: 0.22, r: 0.65, color: DEFAULT_PALETTE[0] },
    { x: 0.82, y: 0.28, r: 0.58, color: DEFAULT_PALETTE[1] },
    { x: 0.72, y: 0.82, r: 0.62, color: DEFAULT_PALETTE[2] },
    { x: 0.2, y: 0.78, r: 0.56, color: DEFAULT_PALETTE[3] },
  ];
  for (const b of blobs) {
    const grad = ctx.createRadialGradient(
      b.x * BLUR_TEX_SIZE,
      b.y * BLUR_TEX_SIZE,
      0,
      b.x * BLUR_TEX_SIZE,
      b.y * BLUR_TEX_SIZE,
      b.r * BLUR_TEX_SIZE,
    );
    grad.addColorStop(0, b.color);
    grad.addColorStop(1, "rgba(0,0,0,0)");
    ctx.globalCompositeOperation = "screen";
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, BLUR_TEX_SIZE, BLUR_TEX_SIZE);
  }
  ctx.globalCompositeOperation = "source-over";
  return canvas;
}

function buildBlurredTextureCanvas(img: HTMLImageElement): HTMLCanvasElement | null {
  try {
    const canvas = document.createElement("canvas");
    canvas.width = BLUR_TEX_SIZE;
    canvas.height = BLUR_TEX_SIZE;
    const ctx = canvas.getContext("2d");
    if (!ctx) return null;

    // Multi-pass soft blur matching FluidWarpEngine's 8-pass blur feel
    ctx.fillStyle = "#000000";
    ctx.fillRect(0, 0, BLUR_TEX_SIZE, BLUR_TEX_SIZE);
    ctx.filter = "blur(14px)";
    ctx.drawImage(img, -12, -12, BLUR_TEX_SIZE + 24, BLUR_TEX_SIZE + 24);
    ctx.filter = "none";

    // Probe pixel read to catch CORS tainting immediately before uploading to WebGL2
    ctx.getImageData(0, 0, 1, 1);

    // Second pass smoothing
    const copy = document.createElement("canvas");
    copy.width = BLUR_TEX_SIZE;
    copy.height = BLUR_TEX_SIZE;
    const copyCtx = copy.getContext("2d");
    if (copyCtx) {
      copyCtx.filter = "blur(10px)";
      copyCtx.drawImage(canvas, -8, -8, BLUR_TEX_SIZE + 16, BLUR_TEX_SIZE + 16);
      copyCtx.filter = "none";
      return copy;
    }
    return canvas;
  } catch {
    return null;
  }
}

function compileShader(gl: WebGL2RenderingContext, type: number, source: string): WebGLShader | null {
  const shader = gl.createShader(type);
  if (!shader) return null;
  gl.shaderSource(shader, source);
  gl.compileShader(shader);
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
    gl.deleteShader(shader);
    return null;
  }
  return shader;
}

function createTexture(gl: WebGL2RenderingContext): WebGLTexture | null {
  const tex = gl.createTexture();
  if (!tex) return null;
  gl.bindTexture(gl.TEXTURE_2D, tex);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
  return tex;
}

/**
 * Dynamic colored fluid gradient background ported from reference-android:
 * - Primary: WebGL2 FluidWarp simplex-noise domain-warped shader (FluidWarpBackground.kt)
 * - Fallback (non-CORS artwork or no WebGL2): 4 rotating blurred circles (DynamicBackgroundRenderer.kt)
 * - Idle fallback: animated multi-blob palette gradient (DynamicLyricsView.kt default colors)
 */
export function DynamicBackground({
  artworkUrl,
  playing = true,
  variant = "fullscreen",
  className = "",
}: DynamicBackgroundProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [useDomFallback, setUseDomFallback] = useState(false);
  const [webglReady, setWebglReady] = useState(false);

  const glStateRef = useRef<{
    gl: WebGL2RenderingContext;
    program: WebGLProgram;
    texCur: WebGLTexture;
    texNext: WebGLTexture;
    uResolution: WebGLUniformLocation | null;
    uTime: WebGLUniformLocation | null;
    uBlend: WebGLUniformLocation | null;
    uIntensity: WebGLUniformLocation | null;
    uSaturation: WebGLUniformLocation | null;
    uDithering: WebGLUniformLocation | null;
    uScale: WebGLUniformLocation | null;
    currentSource: HTMLCanvasElement;
    blendStart: number;
    blending: boolean;
  } | null>(null);

  // Initialize WebGL2 pipeline once
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const gl = canvas.getContext("webgl2", {
      alpha: false,
      antialias: false,
      depth: false,
      stencil: false,
      powerPreference: "low-power",
      preserveDrawingBuffer: true,
    });
    if (!gl) {
      setUseDomFallback(true);
      return;
    }

    const vs = compileShader(gl, gl.VERTEX_SHADER, VERTEX_SHADER_SRC);
    const fs = compileShader(gl, gl.FRAGMENT_SHADER, FRAGMENT_SHADER_SRC);
    if (!vs || !fs) {
      if (vs) gl.deleteShader(vs);
      if (fs) gl.deleteShader(fs);
      setUseDomFallback(true);
      return;
    }

    const program = gl.createProgram();
    if (!program) {
      gl.deleteShader(vs);
      gl.deleteShader(fs);
      setUseDomFallback(true);
      return;
    }
    gl.attachShader(program, vs);
    gl.attachShader(program, fs);
    gl.linkProgram(program);
    gl.deleteShader(vs);
    gl.deleteShader(fs);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
      gl.deleteProgram(program);
      setUseDomFallback(true);
      return;
    }

    const quad = new Float32Array([-1, -1, 1, -1, -1, 1, -1, 1, 1, -1, 1, 1]);
    const buf = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, buf);
    gl.bufferData(gl.ARRAY_BUFFER, quad, gl.STATIC_DRAW);
    const aPos = gl.getAttribLocation(program, "aPos");
    gl.enableVertexAttribArray(aPos);
    gl.vertexAttribPointer(aPos, 2, gl.FLOAT, false, 0, 0);

    const texCur = createTexture(gl);
    const texNext = createTexture(gl);
    if (!texCur || !texNext) {
      gl.deleteProgram(program);
      setUseDomFallback(true);
      return;
    }

    const defaultCanvas = buildDefaultPaletteCanvas();
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, texCur);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, defaultCanvas);
    gl.activeTexture(gl.TEXTURE1);
    gl.bindTexture(gl.TEXTURE_2D, texNext);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, defaultCanvas);

    gl.useProgram(program);
    gl.uniform1i(gl.getUniformLocation(program, "texCur"), 0);
    gl.uniform1i(gl.getUniformLocation(program, "texNext"), 1);

    glStateRef.current = {
      gl,
      program,
      texCur,
      texNext,
      uResolution: gl.getUniformLocation(program, "uResolution"),
      uTime: gl.getUniformLocation(program, "uTime"),
      uBlend: gl.getUniformLocation(program, "uBlend"),
      uIntensity: gl.getUniformLocation(program, "uIntensity"),
      uSaturation: gl.getUniformLocation(program, "uSaturation"),
      uDithering: gl.getUniformLocation(program, "uDithering"),
      uScale: gl.getUniformLocation(program, "uScale"),
      currentSource: defaultCanvas,
      blendStart: 0,
      blending: false,
    };
    setWebglReady(true);

    return () => {
      gl.deleteTexture(texCur);
      gl.deleteTexture(texNext);
      if (buf) gl.deleteBuffer(buf);
      gl.deleteProgram(program);
      glStateRef.current = null;
    };
  }, []);

  // Load artwork texture whenever URL changes; fall back cleanly to DOM rotating circles if CORS blocks WebGL2
  useEffect(() => {
    const state = glStateRef.current;
    if (!artworkUrl) {
      setUseDomFallback(false);
      if (state) {
        const def = buildDefaultPaletteCanvas();
        state.gl.activeTexture(state.gl.TEXTURE0);
        state.gl.bindTexture(state.gl.TEXTURE_2D, state.texCur);
        state.gl.texImage2D(state.gl.TEXTURE_2D, 0, state.gl.RGBA, state.gl.RGBA, state.gl.UNSIGNED_BYTE, state.currentSource);
        state.gl.activeTexture(state.gl.TEXTURE1);
        state.gl.bindTexture(state.gl.TEXTURE_2D, state.texNext);
        state.gl.texImage2D(state.gl.TEXTURE_2D, 0, state.gl.RGBA, state.gl.RGBA, state.gl.UNSIGNED_BYTE, def);
        state.currentSource = def;
        state.blendStart = performance.now();
        state.blending = true;
      }
      return;
    }

    if (!webglReady || !state) {
      setUseDomFallback(true);
      return;
    }

    let cancelled = false;
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.referrerPolicy = "no-referrer";
    img.onload = () => {
      if (cancelled) return;
      const blurred = buildBlurredTextureCanvas(img);
      if (!blurred) {
        setUseDomFallback(true);
        return;
      }
      publishArtworkPalette(artworkUrl, blurred);
      const s = glStateRef.current;
      if (!s) return;
      setUseDomFallback(false);
      try {
        s.gl.activeTexture(s.gl.TEXTURE0);
        s.gl.bindTexture(s.gl.TEXTURE_2D, s.texCur);
        s.gl.texImage2D(s.gl.TEXTURE_2D, 0, s.gl.RGBA, s.gl.RGBA, s.gl.UNSIGNED_BYTE, s.currentSource);
        s.gl.activeTexture(s.gl.TEXTURE1);
        s.gl.bindTexture(s.gl.TEXTURE_2D, s.texNext);
        s.gl.texImage2D(s.gl.TEXTURE_2D, 0, s.gl.RGBA, s.gl.RGBA, s.gl.UNSIGNED_BYTE, blurred);
        s.currentSource = blurred;
        s.blendStart = performance.now();
        s.blending = true;
      } catch {
        setUseDomFallback(true);
      }
    };
    img.onerror = () => {
      if (cancelled) return;
      setUseDomFallback(true);
    };
    img.src = artworkUrl;

    return () => {
      cancelled = true;
    };
  }, [artworkUrl, webglReady]);

  // Animation loop — throttled to ~30fps on a low-res internal buffer (upscaled smoothly by GPU)
  useEffect(() => {
    if (!webglReady || useDomFallback) return;
    let rafId = 0;
    let lastDraw = 0;
    let simTime = 0;
    let lastNow = performance.now();

    const drawFrame = (now: number) => {
      const dt = Math.min(0.1, (now - lastNow) / 1000);
      lastNow = now;
      lastDraw = now;
      simTime += dt * (playing ? 1.85 : 0.7);

      const s = glStateRef.current;
      const canvas = canvasRef.current;
      if (!s || !canvas) return;

      // Render at modest internal resolution; GPU bilinear upscale keeps edges silky & fast
      const rect = canvas.getBoundingClientRect();
      const targetW = Math.max(256, Math.min(512, Math.round(rect.width * 0.4)));
      const targetH = Math.max(256, Math.min(512, Math.round(rect.height * 0.4)));
      if (canvas.width !== targetW || canvas.height !== targetH) {
        canvas.width = targetW;
        canvas.height = targetH;
      }

      let blend = 1.0;
      if (s.blending) {
        const raw = (now - s.blendStart) / TRANSITION_MS;
        if (raw >= 1.0) {
          blend = 1.0;
          s.blending = false;
        } else {
          // Smoothstep crossfade
          blend = raw * raw * (3 - 2 * raw);
        }
      }

      const { gl } = s;
      gl.viewport(0, 0, canvas.width, canvas.height);
      gl.useProgram(s.program);
      gl.uniform2f(s.uResolution, canvas.width, canvas.height);
      gl.uniform1f(s.uTime, simTime);
      gl.uniform1f(s.uBlend, blend);
      gl.uniform1f(s.uIntensity, 1.0);
      gl.uniform1f(s.uSaturation, variant === "ambient" ? 1.35 : 1.5);
      gl.uniform1f(s.uDithering, 0.008);
      gl.uniform1f(s.uScale, 1.0);
      gl.drawArrays(gl.TRIANGLES, 0, 6);
    };

    const frame = (now: number) => {
      rafId = window.requestAnimationFrame(frame);
      if (document.hidden) {
        lastNow = now;
        return;
      }
      // Cap at ~30fps for fluid warp (completely smooth for slow noise & saves GPU for liquid glass)
      if (now - lastDraw < 32) return;
      drawFrame(now);
    };

    drawFrame(performance.now());
    rafId = window.requestAnimationFrame(frame);
    return () => window.cancelAnimationFrame(rafId);
  }, [webglReady, useDomFallback, playing, variant]);

  return (
    <div
      className={`dyn-bg dyn-bg--${variant}${playing ? " is-playing" : ""}${className ? ` ${className}` : ""}`}
      aria-hidden="true"
    >
      <canvas
        ref={canvasRef}
        className="dyn-bg-canvas"
        style={{ opacity: useDomFallback ? 0 : 1 }}
      />
      {useDomFallback && artworkUrl && (
        // 1:1 DOM fallback of DynamicBackgroundRenderer.kt: 4 rotating circular-clipped blurred layers
        <div className="dyn-bg-circles">
          <img className="dyn-bg-circle dyn-bg-circle--bg" src={artworkUrl} alt="" referrerPolicy="no-referrer" />
          <img className="dyn-bg-circle dyn-bg-circle--center" src={artworkUrl} alt="" referrerPolicy="no-referrer" />
          <img className="dyn-bg-circle dyn-bg-circle--left" src={artworkUrl} alt="" referrerPolicy="no-referrer" />
          <img className="dyn-bg-circle dyn-bg-circle--right" src={artworkUrl} alt="" referrerPolicy="no-referrer" />
        </div>
      )}
      <div className="dyn-bg-scrim" />
    </div>
  );
}
