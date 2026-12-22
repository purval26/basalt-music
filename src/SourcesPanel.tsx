import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ObsidianGlassButton, ObsidianGlassCard } from "@/components/liquid-glass/ObsidianGlass";

export function SourcesPanel() {
  const [addonUrl, setAddonUrl] = useState("");
  const [webdavUrl, setWebdavUrl] = useState("");
  const [webdavUser, setWebdavUser] = useState("");
  const [webdavPass, setWebdavPass] = useState("");
  const [smbHost, setSmbHost] = useState("");
  const [smbShare, setSmbShare] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [status, setStatus] = useState<{ ok: boolean; text: string } | null>(null);

  const runProbe = async (key: string, cmd: string, args: Record<string, unknown>) => {
    setBusy(key);
    setStatus(null);
    try {
      const msg = await invoke<string>(cmd, args);
      setStatus({ ok: true, text: msg });
    } catch (e) {
      setStatus({ ok: false, text: String(e) });
    } finally {
      setBusy(null);
    }
  };

  return (
    <ObsidianGlassCard className="p-4">
      <div className="jadoo-panel" aria-label="Sources and Remote Library Diagnostics" style={{ padding: 0, border: 0, background: "transparent", boxShadow: "none" }}>
        <div className="jadoo-header">
          <span className="eyebrow">ADDONS · REMOTE LIBRARY DIAGNOSTICS</span>
        </div>

        <div className="auth-row">
          <input
            value={addonUrl}
            onChange={(e) => setAddonUrl(e.target.value)}
            placeholder="Addon URL (Subsonic / Navidrome / REST)"
            spellCheck={false}
          />
          <ObsidianGlassButton
            disabled={busy !== null || !addonUrl.trim()}
            onClick={() => void runProbe("addon", "test_addon_server_cmd", { url: addonUrl.trim() })}
          >
            {busy === "addon" ? "Testing…" : "Test Addon"}
          </ObsidianGlassButton>
        </div>

        <div className="auth-row" style={{ flexWrap: "wrap" }}>
          <input
            value={webdavUrl}
            onChange={(e) => setWebdavUrl(e.target.value)}
            placeholder="WebDAV server URL"
            spellCheck={false}
            style={{ flex: "1 1 180px" }}
          />
          <input
            value={webdavUser}
            onChange={(e) => setWebdavUser(e.target.value)}
            placeholder="User"
            style={{ width: 90 }}
          />
          <input
            type="password"
            value={webdavPass}
            onChange={(e) => setWebdavPass(e.target.value)}
            placeholder="Password"
            style={{ width: 90 }}
          />
          <ObsidianGlassButton
            disabled={busy !== null || !webdavUrl.trim()}
            onClick={() =>
              void runProbe("webdav", "test_webdav_library", {
                url: webdavUrl.trim(),
                username: webdavUser.trim(),
                password: webdavPass,
              })
            }
          >
            {busy === "webdav" ? "Testing…" : "Test WebDAV"}
          </ObsidianGlassButton>
        </div>

        <div className="auth-row">
          <input
            value={smbHost}
            onChange={(e) => setSmbHost(e.target.value)}
            placeholder="SMB Host / IP"
            spellCheck={false}
          />
          <input
            value={smbShare}
            onChange={(e) => setSmbShare(e.target.value)}
            placeholder="Share Name"
            spellCheck={false}
          />
          <ObsidianGlassButton
            disabled={busy !== null || !smbHost.trim() || !smbShare.trim()}
            onClick={() =>
              void runProbe("smb", "test_smb_library", {
                host: smbHost.trim(),
                share: smbShare.trim(),
              })
            }
          >
            {busy === "smb" ? "Testing…" : "Test SMB"}
          </ObsidianGlassButton>
        </div>

        {status && (
          <p className="auth-message" style={{ color: status.ok ? "#7ee787" : "#ff7b72" }}>
            {status.text}
          </p>
        )}
      </div>
    </ObsidianGlassCard>
  );
}
