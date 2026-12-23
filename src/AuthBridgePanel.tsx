import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  ObsidianGlassButton,
  ObsidianGlassCard,
  ObsidianGlassInput,
} from "@/components/liquid-glass/ObsidianGlass";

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
  youtubeNeedsRelogin: boolean;
  youtubeVisitorDataSet: boolean;
  youtubeAuthUser: string | null;
  youtubePageId: string | null;
  youtubeAccountName: string | null;
  youtubeAccountEmail: string | null;
  youtubeAccountAvatarUrl: string | null;
}

type Props = {
  refreshSignal?: number;
};

export function AuthBridgePanel({ refreshSignal = 0 }: Props) {
  const [status, setStatus] = useState<AuthBridgeStatus | null>(null);
  const [spDcInput, setSpDcInput] = useState("");
  const [poInput, setPoInput] = useState("");
  const [ytCookieInput, setYtCookieInput] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [confirmClear, setConfirmClear] = useState(false);
  const [message, setMessage] = useState<{ ok: boolean; text: string } | null>(null);

  useEffect(() => {
    void invoke<AuthBridgeStatus>("get_auth_bridge_status")
      .then(setStatus)
      .catch(() => {});
  }, [refreshSignal]);

  const run = async (key: string, fn: () => Promise<AuthBridgeStatus | unknown>, okMsg: string) => {
    setBusy(key);
    setMessage(null);
    try {
      await fn();
      const next = await invoke<AuthBridgeStatus>("get_auth_bridge_status");
      setStatus(next);
      setMessage({ ok: true, text: okMsg });
    } catch (error) {
      setMessage({ ok: false, text: String(error) });
    } finally {
      setBusy(null);
    }
  };

  return (
    <ObsidianGlassCard className="p-4">
      <div
        className="jadoo-panel auth-bridge-panel"
        aria-label="Auth Bridges"
        style={{ padding: 0, border: 0, background: "transparent", boxShadow: "none" }}
      >
        <div className="jadoo-header">
          <span className="eyebrow">WEBVIEW2 AUTH BRIDGES</span>
          {confirmClear ? (
            <div className="auth-confirm-group">
              <ObsidianGlassButton
                variant="tinted"
                disabled={busy !== null}
                onClick={() => {
                  setConfirmClear(false);
                  void run("clear", () => invoke("clear_auth_bridges"), "Cleared auth sessions");
                }}
              >
                Confirm Clear
              </ObsidianGlassButton>
              <ObsidianGlassButton
                disabled={busy !== null}
                onClick={() => setConfirmClear(false)}
              >
                Cancel
              </ObsidianGlassButton>
            </div>
          ) : (
            <ObsidianGlassButton
              disabled={busy !== null}
              onClick={() => setConfirmClear(true)}
            >
              Clear Sessions
            </ObsidianGlassButton>
          )}
        </div>

        <div className="jadoo-status-row">
          <span className={status?.monochromeSessionReady ? "status-chip active" : "status-chip"}>
            <span className={`status-dot ${status?.monochromeSessionReady ? "ok" : ""}`} />
            Monochrome: {status?.monochromeSessionReady ? "Session Active" : "Not verified"}
          </span>
          <span className={status?.spotifyTokenReady ? "status-chip active" : "status-chip"}>
            <span className={`status-dot ${status?.spotifyTokenReady ? "ok" : ""}`} />
            Spotify:{" "}
            {status?.spotifyTokenReady
              ? status.spotifyClientTokenReady
                ? "Token + Client Ready"
                : "Token Ready"
              : status?.spotifySpDcSet
                ? "sp_dc set"
                : "Not linked"}
          </span>
          <span
            className={
              status?.youtubeNeedsRelogin
                ? "status-chip err"
                : status?.youtubeLoggedIn
                  ? "status-chip active"
                  : "status-chip"
            }
          >
            <span
              className={`status-dot ${
                status?.youtubeNeedsRelogin ? "err" : status?.youtubeLoggedIn ? "ok" : ""
              }`}
            />
            YT Music:{" "}
            {status?.youtubeNeedsRelogin
              ? "Expired"
              : status?.youtubeLoggedIn
                ? status.youtubeAccountName || "Signed In"
                : "Not linked"}
          </span>
          <span
            className={
              status?.poTokenCachedCount || status?.poTokenManualSet
                ? "status-chip active"
                : "status-chip"
            }
          >
            <span
              className={`status-dot ${
                status?.poTokenCachedCount || status?.poTokenManualSet ? "ok" : ""
              }`}
            />
            PoToken:{" "}
            {status?.poTokenManualSet
              ? "Manual"
              : status?.poTokenCachedCount
                ? `${status.poTokenCachedCount} cached`
                : "None"}
          </span>
        </div>

        <div className="auth-row">
          <ObsidianGlassInput
            size="sm"
            className="flex-1"
            type="password"
            aria-label="Spotify sp_dc cookie"
            value={spDcInput}
            onValueChange={setSpDcInput}
            placeholder="Spotify sp_dc cookie"
            spellCheck={false}
          />
          <ObsidianGlassButton
            disabled={busy !== null || !spDcInput.trim()}
            onClick={() =>
              void run(
                "spdc",
                async () => {
                  await invoke("set_spotify_sp_dc", { spDc: spDcInput.trim() });
                  setSpDcInput("");
                  return invoke("harvest_spotify_token");
                },
                "Spotify token harvested via hidden WebView2"
              )
            }
          >
            {busy === "spdc" ? "Harvesting…" : "Link Spotify"}
          </ObsidianGlassButton>
        </div>

        <div className="auth-row">
          <ObsidianGlassInput
            size="sm"
            className="flex-1"
            type="password"
            aria-label="Optional manual YouTube PoToken"
            value={poInput}
            onValueChange={setPoInput}
            placeholder="Optional manual YouTube PoToken"
            spellCheck={false}
          />
          <ObsidianGlassButton
            disabled={busy !== null}
            onClick={() =>
              void run(
                "pot",
                async () => {
                  if (poInput.trim()) {
                    await invoke("set_manual_po_token", { token: poInput.trim() });
                    setPoInput("");
                    return;
                  }
                  return invoke("mint_youtube_po_token", { visitorData: "" });
                },
                poInput.trim() ? "Manual PoToken saved" : "PoToken minted"
              )
            }
          >
            {busy === "pot" ? "Minting…" : poInput.trim() ? "Save PoToken" : "Mint PoToken"}
          </ObsidianGlassButton>
        </div>

        <div className="auth-row">
          <ObsidianGlassInput
            size="sm"
            className="flex-1"
            type="password"
            aria-label="Optional YouTube Music Cookie header"
            value={ytCookieInput}
            onValueChange={setYtCookieInput}
            placeholder="Optional music.youtube.com Cookie header"
            spellCheck={false}
          />
          <ObsidianGlassButton
            disabled={busy !== null}
            onClick={() =>
              void run(
                "ytlogin",
                async () => {
                  if (ytCookieInput.trim()) {
                    await invoke("set_youtube_cookie", {
                      cookie: ytCookieInput.trim(),
                      visitorData: null,
                    });
                    setYtCookieInput("");
                    return;
                  }
                  return invoke("login_youtube_music");
                },
                ytCookieInput.trim()
                  ? "YouTube Music cookie saved"
                  : "YouTube Music signed in via WebView2"
              )
            }
          >
            {busy === "ytlogin"
              ? "Signing in…"
              : ytCookieInput.trim()
                ? "Save YT Cookie"
                : "Sign in YT Music"}
          </ObsidianGlassButton>
        </div>

        <div className="auth-actions">
          <ObsidianGlassButton
            disabled={busy !== null}
            onClick={() =>
              void run(
                "mono",
                () => invoke("solve_monochrome_turnstile", { interactive: true }),
                "Monochrome Turnstile verified"
              )
            }
          >
            {busy === "mono" ? "Verifying…" : "Verify Monochrome (Turnstile)"}
          </ObsidianGlassButton>
        </div>

        {message && (
          <p className={`auth-message ${message.ok ? "ok" : "err"}`}>{message.text}</p>
        )}
      </div>
    </ObsidianGlassCard>
  );
}
