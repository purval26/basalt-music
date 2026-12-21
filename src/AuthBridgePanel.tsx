import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

interface AuthBridgeStatus {
  spotifySpDcSet: boolean;
  spotifyTokenReady: boolean;
  spotifyTokenExpiresAtMs: number | null;
  spotifyClientTokenReady: boolean;
  monochromeSessionReady: boolean;
  monochromeSessionExpires: string | null;
  poTokenCachedCount: number;
  poTokenManualSet: boolean;
  youtubeLoggedIn: boolean;
  youtubeVisitorDataSet: boolean;
}

export function AuthBridgePanel() {
  const [status, setStatus] = useState<AuthBridgeStatus | null>(null);
  const [spDcInput, setSpDcInput] = useState("");
  const [poInput, setPoInput] = useState("");
  const [ytCookieInput, setYtCookieInput] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);

  useEffect(() => {
    void invoke<AuthBridgeStatus>("get_auth_bridge_status")
      .then(setStatus)
      .catch(() => {});
  }, []);

  const run = async (key: string, fn: () => Promise<AuthBridgeStatus | unknown>, okMsg: string) => {
    setBusy(key);
    setMessage(null);
    try {
      await fn();
      const next = await invoke<AuthBridgeStatus>("get_auth_bridge_status");
      setStatus(next);
      setMessage(okMsg);
    } catch (error) {
      setMessage(String(error));
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="jadoo-panel auth-bridge-panel" aria-label="Auth Bridges">
      <div className="jadoo-header">
        <span className="eyebrow">WEBVIEW2 AUTH BRIDGES</span>
        <button
          className="secondary-button"
          disabled={busy !== null}
          onClick={() => void run("clear", () => invoke("clear_auth_bridges"), "Cleared auth sessions")}
        >
          Clear Sessions
        </button>
      </div>

      <div className="jadoo-status-row">
        <span className={status?.monochromeSessionReady ? "status-chip active" : "status-chip"}>
          Monochrome: {status?.monochromeSessionReady ? "Session Active" : "Not verified"}
        </span>
        <span className={status?.spotifyTokenReady ? "status-chip active" : "status-chip"}>
          Spotify: {status?.spotifyTokenReady ? (status.spotifyClientTokenReady ? "Token + Client Ready" : "Token Ready") : (status?.spotifySpDcSet ? "sp_dc set" : "Not linked")}
        </span>
        <span className={status?.youtubeLoggedIn ? "status-chip active" : "status-chip"}>
          YT Music: {status?.youtubeLoggedIn ? "Signed In" : "Not linked"}
        </span>
        <span className={(status?.poTokenCachedCount || status?.poTokenManualSet) ? "status-chip active" : "status-chip"}>
          PoToken: {status?.poTokenManualSet ? "Manual" : (status?.poTokenCachedCount ? status.poTokenCachedCount + " cached" : "None")}
        </span>
      </div>

      <div className="auth-row">
        <input
          type="password"
          value={spDcInput}
          onChange={(e) => setSpDcInput(e.target.value)}
          placeholder="Spotify sp_dc cookie"
          spellCheck={false}
        />
        <button
          className="secondary-button"
          disabled={busy !== null || !spDcInput.trim()}
          onClick={() => void run("spdc", async () => {
            await invoke("set_spotify_sp_dc", { spDc: spDcInput.trim() });
            setSpDcInput("");
            return invoke("harvest_spotify_token");
          }, "Spotify token harvested via hidden WebView2")}
        >
          {busy === "spdc" ? "Harvesting…" : "Link Spotify"}
        </button>
      </div>

      <div className="auth-row">
        <input
          type="password"
          value={poInput}
          onChange={(e) => setPoInput(e.target.value)}
          placeholder="Optional manual YouTube PoToken"
          spellCheck={false}
        />
        <button
          className="secondary-button"
          disabled={busy !== null}
          onClick={() => void run("pot", async () => {
            if (poInput.trim()) {
              await invoke("set_manual_po_token", { token: poInput.trim() });
              setPoInput("");
              return;
            }
            return invoke("mint_youtube_po_token", { visitorData: "" });
          }, poInput.trim() ? "Manual PoToken saved" : "PoToken minted")}
        >
          {busy === "pot" ? "Minting…" : (poInput.trim() ? "Save PoToken" : "Mint PoToken")}
        </button>
      </div>

      <div className="auth-row">
        <input
          type="password"
          value={ytCookieInput}
          onChange={(e) => setYtCookieInput(e.target.value)}
          placeholder="Optional music.youtube.com Cookie header"
          spellCheck={false}
        />
        <button
          className="secondary-button"
          disabled={busy !== null}
          onClick={() => void run("ytlogin", async () => {
            if (ytCookieInput.trim()) {
              await invoke("set_youtube_cookie", { cookie: ytCookieInput.trim(), visitorData: null });
              setYtCookieInput("");
              return;
            }
            return invoke("login_youtube_music");
          }, ytCookieInput.trim() ? "YouTube Music cookie saved" : "YouTube Music signed in via WebView2")}
        >
          {busy === "ytlogin" ? "Signing in…" : (ytCookieInput.trim() ? "Save YT Cookie" : "Sign in YT Music")}
        </button>
      </div>

      <div className="auth-actions">
        <button
          className="secondary-button"
          disabled={busy !== null}
          onClick={() => void run("mono", () => invoke("solve_monochrome_turnstile", { interactive: true }), "Monochrome Turnstile verified")}
        >
          {busy === "mono" ? "Verifying…" : "Verify Monochrome (Turnstile)"}
        </button>
      </div>

      {message && <p className="auth-message">{message}</p>}
    </div>
  );
}
