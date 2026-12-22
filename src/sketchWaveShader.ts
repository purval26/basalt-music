/**
 * Exact 1:1 WebGL GLSL ES 1.00 port of CINEMATIC_PENCIL_WAVE_AGSL
 * from reference-android SketchArtworkTransition.kt:147-313.
 */

const VERTEX_SHADER_SRC = `
attribute vec2 aPos;
void main() {
  gl_Position = vec4(aPos, 0.0, 1.0);
}
`;

const FRAGMENT_SHADER_SRC = `
precision highp float;

uniform sampler2D uArt;
uniform vec2 uSize;
uniform float uProgress;
uniform float uMode;
uniform float uDir;
uniform float uBand;
uniform float uGlow;

float lumOf(vec3 c) {
  return dot(c, vec3(0.299, 0.587, 0.114));
}

vec4 evalArt(vec2 coord) {
  vec2 uv = clamp(coord / max(uSize, vec2(1.0)), 0.0, 1.0);
  // fragCoord is already top-left origin (uSize.y - gl_FragCoord.y) and texImage2D uploads
  // HTML canvases top-to-bottom without UNPACK_FLIP_Y_WEBGL, so uv.y=0 maps to the top row.
  return texture2D(uArt, uv);
}

void main() {
  vec2 fragCoord = vec2(gl_FragCoord.x, uSize.y - gl_FragCoord.y);
  float u = clamp(fragCoord.x / max(uSize.x, 1.0), 0.0, 1.0);
  float v = clamp(fragCoord.y / max(uSize.y, 1.0), 0.0, 1.0);
  float axis = (uDir > 0.0) ? u : (1.0 - u);

  // Sculpted calligraphic diagonal + parabolic arc frontier with organic multi-harmonic ripples
  float band = max(uBand, 0.04);
  float vCentered = v - 0.5;
  float diag = vCentered * 0.16;
  float bow = (vCentered * vCentered) * 0.44;
  float silk = sin(v * 7.2 + uProgress * 6.0) * 0.030
             + sin(v * 17.0 - uProgress * 8.5) * 0.012
             + cos(axis * 9.0 + v * 11.0) * 0.012;
  float frontPos = clamp(axis + diag + bow + silk, 0.0, 1.24);
  float mWave = smoothstep(0.0, 1.0, (uProgress * (1.28 + band) - frontPos) / band);
  float zWave = clamp(sin(mWave * 3.14159265), 0.0, 1.0);

  // Optical refraction + subtle chromatic prism split ONLY along active wave crest (0 at m=0 & m=1)
  float refractAmt = (uMode < 2.5) ? (zWave * zWave) : 0.0;
  vec2 refractDelta = vec2(
    -uDir * refractAmt * 13.0,
    cos(v * 12.0 + uProgress * 6.0) * refractAmt * 5.5
  );
  vec2 sampleCoord = fragCoord + refractDelta;

  vec4 center = evalArt(sampleCoord);
  vec4 rawCenter = evalArt(fragCoord);

  // Subtle RGB dispersion shimmer on the lens crest; blends cleanly to exact center when zWave==0
  float splitPx = refractAmt * 4.2;
  float rSplit = evalArt(sampleCoord + vec2(uDir * splitPx, 0.0)).r;
  float bSplit = evalArt(sampleCoord - vec2(uDir * splitPx, 0.0)).b;
  vec4 lensCenter = vec4(
    mix(center.r, rSplit, refractAmt * 0.65),
    center.g,
    mix(center.b, bSplit, refractAmt * 0.65),
    center.a
  );

  float l0 = lumOf(center.rgb);

  // Three-ring anisotropic sampling for ColorDodge graphite tone & multi-weight contours
  float r1 = 1.4;
  float r3 = 7.5;
  float d2 = 2.7;
  float d3 = 5.3;

  vec3 cN1  = evalArt(sampleCoord + vec2( 0.0, -r1)).rgb;
  vec3 cS1  = evalArt(sampleCoord + vec2( 0.0,  r1)).rgb;
  vec3 cW1  = evalArt(sampleCoord + vec2(-r1,  0.0)).rgb;
  vec3 cE1  = evalArt(sampleCoord + vec2( r1,  0.0)).rgb;

  vec3 cNW2 = evalArt(sampleCoord + vec2(-d2, -d2)).rgb;
  vec3 cNE2 = evalArt(sampleCoord + vec2( d2, -d2)).rgb;
  vec3 cSW2 = evalArt(sampleCoord + vec2(-d2,  d2)).rgb;
  vec3 cSE2 = evalArt(sampleCoord + vec2( d2,  d2)).rgb;

  vec3 cN3  = evalArt(sampleCoord + vec2( 0.0, -r3)).rgb;
  vec3 cS3  = evalArt(sampleCoord + vec2( 0.0,  r3)).rgb;
  vec3 cW3  = evalArt(sampleCoord + vec2(-r3,  0.0)).rgb;
  vec3 cE3  = evalArt(sampleCoord + vec2( r3,  0.0)).rgb;
  vec3 cNW3 = evalArt(sampleCoord + vec2(-d3, -d3)).rgb;
  vec3 cNE3 = evalArt(sampleCoord + vec2( d3, -d3)).rgb;
  vec3 cSW3 = evalArt(sampleCoord + vec2(-d3,  d3)).rgb;
  vec3 cSE3 = evalArt(sampleCoord + vec2( d3,  d3)).rgb;

  float blurWide = (
    l0 + lumOf(cN1) + lumOf(cS1) + lumOf(cW1) + lumOf(cE1) +
    lumOf(cNW2) + lumOf(cNE2) + lumOf(cSW2) + lumOf(cSE2) +
    lumOf(cN3) + lumOf(cS3) + lumOf(cW3) + lumOf(cE3) +
    lumOf(cNW3) + lumOf(cNE3) + lumOf(cSW3) + lumOf(cSE3)
  ) / 17.0;

  float dRaw = clamp(l0 / max(blurWide + 0.03, 0.03), 0.0, 1.25) * 0.96;
  float dodgeTone = clamp(dRaw * dRaw * (1.28 - 0.28 * dRaw), 0.0, 1.0);

  vec3 gxFine = cE1 - cW1;
  vec3 gyFine = cS1 - cN1;
  float edgeFine = max(
    length(vec2(gxFine.r, gyFine.r)),
    max(length(vec2(gxFine.g, gyFine.g)), length(vec2(gxFine.b, gyFine.b)))
  );

  vec3 gxBroad = (cNE2 + cSE2 - cNW2 - cSW2) * 0.7 + (cE3 - cW3) * 0.5;
  vec3 gyBroad = (cSW2 + cSE2 - cNW2 - cNE2) * 0.7 + (cS3 - cN3) * 0.5;
  float edgeBroad = max(
    length(vec2(gxBroad.r, gyBroad.r)),
    max(length(vec2(gxBroad.g, gyBroad.g)), length(vec2(gxBroad.b, gyBroad.b)))
  );

  float strokeWeight = clamp((edgeFine - 0.035) * 1.65 + (edgeBroad - 0.09) * 0.95, 0.0, 0.94);

  float shadowAmt = 1.0 - smoothstep(0.06, 0.54, l0);
  float deepShadow = 1.0 - smoothstep(0.02, 0.28, l0);
  float hatch1 = 0.5 + 0.5 * sin((fragCoord.x + fragCoord.y) * 0.88 + sin(fragCoord.x * 0.055) * 1.15);
  float hatch2 = 0.5 + 0.5 * sin((fragCoord.x - fragCoord.y) * 0.96 + cos(fragCoord.y * 0.055) * 1.15);

  float hatchStroke = shadowAmt * (1.0 - smoothstep(0.18, 0.68, hatch1)) * 0.28
                    + deepShadow * (1.0 - smoothstep(0.22, 0.72, hatch2)) * 0.25;

  float graphite = clamp(1.0 - dodgeTone * (1.0 - strokeWeight) + hatchStroke, 0.0, 0.95);
  float val = clamp(1.0 - graphite, 0.04, 0.98);
  float paperGrain = (sin(fragCoord.x * 1.37 + fragCoord.y * 0.91) * cos(fragCoord.x * 0.53 - fragCoord.y * 1.61)) * 0.020;
  vec3 paperRgb = clamp(vec3(0.958, 0.953, 0.934) + vec3(paperGrain), vec3(0.0), vec3(1.0));
  vec3 leadRgb = vec3(0.092, 0.102, 0.132);
  vec4 pencilPx = vec4(mix(leadRgb, paperRgb, val) * center.a, center.a);

  // Stage 4: Directional-Radial Watercolor & Light Bloom -> Exact Vivid Music Image
  if (uMode > 2.5) {
    float p = clamp(uProgress, 0.0, 1.0);
    float originX = (uDir > 0.0) ? 0.20 : 0.80;
    float radDist = length(vec2(u - originX, (v - 0.46) * 0.86));
    float skLum = clamp(dot(pencilPx.rgb, vec3(0.299, 0.587, 0.114)), 0.0, 1.0);
    float micro = sin(u * 19.0 + cos(v * 17.0) * 1.5) * 0.026;

    float threshold = clamp(radDist * 0.55 + skLum * 0.24 + micro, 0.0, 0.86);
    float startP = threshold * (1.0 - p);
    float f = clamp(smoothstep(startP, startP + 0.28, p) * 0.74 + smoothstep(0.0, 1.0, p) * 0.26, 0.0, 1.0);

    float rim = sin(clamp(f, 0.0, 1.0) * 3.14159265);
    float bloomSheen = (rim * rim * rim) * 0.20 * (1.0 - smoothstep(0.84, 1.0, p));

    vec4 mixed = mix(pencilPx, rawCenter, f);
    mixed.rgb = clamp(mixed.rgb + vec3(1.0, 0.96, 0.90) * (bloomSheen * rawCenter.a), vec3(0.0), vec3(rawCenter.a));
    gl_FragColor = mixed;
    return;
  }

  vec4 fromPx;
  vec4 toPx;
  if (uMode < 0.5) {
    fromPx = lensCenter;
    toPx = pencilPx;
  } else if (uMode < 1.5) {
    fromPx = pencilPx;
    toPx = vec4(0.0);
  } else {
    fromPx = vec4(0.0);
    toPx = pencilPx;
  }

  vec4 outPx = mix(fromPx, toPx, mWave);
  float alphaOut = outPx.a;

  // Dual-tint optical prism glow along the sculpted curved wave frontier
  float gCore = (zWave * zWave * zWave) * uGlow * smoothstep(0.03, 0.38, alphaOut);
  float gTrail = (zWave * zWave) * uGlow * 0.50 * smoothstep(0.03, 0.38, alphaOut);
  vec3 prismGlow = vec3(1.0, 0.98, 0.94) * (gCore * alphaOut)
                 + vec3(0.72, 0.90, 1.0) * (gTrail * alphaOut * 0.45);
  outPx.rgb = clamp(outPx.rgb + prismGlow, vec3(0.0), vec3(alphaOut));
  gl_FragColor = outPx;
}
`;

export type SketchWaveRenderer = {
  render: (
    artSource: HTMLCanvasElement,
    width: number,
    height: number,
    progress: number,
    mode: 0 | 1 | 2 | 3,
    dir: number,
    band: number,
    glow: number
  ) => boolean;
  dispose: () => void;
};

function compileShader(gl: WebGLRenderingContext, type: number, src: string): WebGLShader | null {
  const shader = gl.createShader(type);
  if (!shader) return null;
  gl.shaderSource(shader, src);
  gl.compileShader(shader);
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
    gl.deleteShader(shader);
    return null;
  }
  return shader;
}

export function createSketchWaveRenderer(width: number, height: number): SketchWaveRenderer | null {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const gl = canvas.getContext("webgl", {
    alpha: true,
    premultipliedAlpha: true,
    antialias: false,
    preserveDrawingBuffer: true,
  });
  if (!gl) return null;

  const vs = compileShader(gl, gl.VERTEX_SHADER, VERTEX_SHADER_SRC);
  const fs = compileShader(gl, gl.FRAGMENT_SHADER, FRAGMENT_SHADER_SRC);
  if (!vs || !fs) {
    if (vs) gl.deleteShader(vs);
    if (fs) gl.deleteShader(fs);
    return null;
  }

  const program = gl.createProgram();
  if (!program) return null;
  gl.attachShader(program, vs);
  gl.attachShader(program, fs);
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
    gl.deleteProgram(program);
    gl.deleteShader(vs);
    gl.deleteShader(fs);
    return null;
  }

  const quad = new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]);
  const buf = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buf);
  gl.bufferData(gl.ARRAY_BUFFER, quad, gl.STATIC_DRAW);

  const aPos = gl.getAttribLocation(program, "aPos");
  gl.enableVertexAttribArray(aPos);
  gl.vertexAttribPointer(aPos, 2, gl.FLOAT, false, 0, 0);

  const tex = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, tex);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);

  const uArt = gl.getUniformLocation(program, "uArt");
  const uSize = gl.getUniformLocation(program, "uSize");
  const uProgress = gl.getUniformLocation(program, "uProgress");
  const uMode = gl.getUniformLocation(program, "uMode");
  const uDir = gl.getUniformLocation(program, "uDir");
  const uBand = gl.getUniformLocation(program, "uBand");
  const uGlow = gl.getUniformLocation(program, "uGlow");

  let lastArt: HTMLCanvasElement | null = null;

  return {
    render(artSource, w, h, progress, mode, dir, band, glow) {
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
      }
      gl.viewport(0, 0, w, h);
      gl.clearColor(0, 0, 0, 0);
      gl.clear(gl.COLOR_BUFFER_BIT);
      gl.useProgram(program);

      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, tex);
      if (lastArt !== artSource) {
        try {
          gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, artSource);
          lastArt = artSource;
        } catch {
          return false;
        }
      }

      gl.uniform1i(uArt, 0);
      gl.uniform2f(uSize, w, h);
      gl.uniform1f(uProgress, progress);
      gl.uniform1f(uMode, mode);
      gl.uniform1f(uDir, dir);
      gl.uniform1f(uBand, band);
      gl.uniform1f(uGlow, glow);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
      return true;
    },
    dispose() {
      gl.deleteTexture(tex);
      gl.deleteBuffer(buf);
      gl.deleteProgram(program);
      gl.deleteShader(vs);
      gl.deleteShader(fs);
    },
  };
}

export function getSketchWaveCanvas(renderer: SketchWaveRenderer): HTMLCanvasElement | null {
  // Handled via dedicated helper below
  void renderer;
  return null;
}

export function createSketchWaveController(width: number, height: number) {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const gl = canvas.getContext("webgl", {
    alpha: true,
    premultipliedAlpha: true,
    antialias: false,
    preserveDrawingBuffer: true,
  });
  if (!gl) return null;

  const vs = compileShader(gl, gl.VERTEX_SHADER, VERTEX_SHADER_SRC);
  const fs = compileShader(gl, gl.FRAGMENT_SHADER, FRAGMENT_SHADER_SRC);
  if (!vs || !fs) {
    if (vs) gl.deleteShader(vs);
    if (fs) gl.deleteShader(fs);
    return null;
  }

  const program = gl.createProgram();
  if (!program) return null;
  gl.attachShader(program, vs);
  gl.attachShader(program, fs);
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
    gl.deleteProgram(program);
    gl.deleteShader(vs);
    gl.deleteShader(fs);
    return null;
  }

  const quad = new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]);
  const buf = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buf);
  gl.bufferData(gl.ARRAY_BUFFER, quad, gl.STATIC_DRAW);

  const aPos = gl.getAttribLocation(program, "aPos");
  gl.enableVertexAttribArray(aPos);
  gl.vertexAttribPointer(aPos, 2, gl.FLOAT, false, 0, 0);

  const tex = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, tex);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);

  const uArt = gl.getUniformLocation(program, "uArt");
  const uSize = gl.getUniformLocation(program, "uSize");
  const uProgress = gl.getUniformLocation(program, "uProgress");
  const uMode = gl.getUniformLocation(program, "uMode");
  const uDir = gl.getUniformLocation(program, "uDir");
  const uBand = gl.getUniformLocation(program, "uBand");
  const uGlow = gl.getUniformLocation(program, "uGlow");

  let lastArt: HTMLCanvasElement | null = null;

  return {
    canvas,
    render(
      artSource: HTMLCanvasElement,
      progress: number,
      mode: 0 | 1 | 2 | 3,
      dir = 1.0,
      band = 0.14,
      glow = 0.55
    ): boolean {
      const w = canvas.width;
      const h = canvas.height;
      gl.viewport(0, 0, w, h);
      gl.clearColor(0, 0, 0, 0);
      gl.clear(gl.COLOR_BUFFER_BIT);
      gl.useProgram(program);

      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, tex);
      if (lastArt !== artSource) {
        try {
          gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, artSource);
          lastArt = artSource;
        } catch {
          return false;
        }
      }

      gl.uniform1i(uArt, 0);
      gl.uniform2f(uSize, w, h);
      gl.uniform1f(uProgress, progress);
      gl.uniform1f(uMode, mode);
      gl.uniform1f(uDir, dir);
      gl.uniform1f(uBand, band);
      gl.uniform1f(uGlow, glow);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
      return true;
    },
    dispose() {
      gl.deleteTexture(tex);
      gl.deleteBuffer(buf);
      gl.deleteProgram(program);
      gl.deleteShader(vs);
      gl.deleteShader(fs);
    },
  };
}
