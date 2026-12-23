import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  ObsidianGlassButton,
  ObsidianGlassCard,
  ObsidianGlassInput,
} from "@/components/liquid-glass/ObsidianGlass";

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
      <div
        className="jadoo-panel"
        aria-label="Sources and Remote Library Diagnostics"
        style={{ padding: 0, border: 0, background: "transparent", boxShadow: "none" }}
      >
        <div className="jadoo-header">
          <span className="eyebrow">ADDONS · REMOTE LIBRARY DIAGNOSTICS</span>
        </div>

        <div className="auth-row">
          <ObsidianGlassInput
            size="sm"
            className="flex-1"
            aria-label="Addon URL"
            value={addonUrl}
            onValueChange={setAddonUrl}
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
          <ObsidianGlassInput
            size="sm"
            className="flex-1"
            style={{ minWidth: 180 }}
            aria-label="WebDAV server URL"
            value={webdavUrl}
            onValueChange={setWebdavUrl}
            placeholder="WebDAV server URL"
            spellCheck={false}
          />
          <ObsidianGlassInput
            size="sm"
            clearable={false}
            style={{ width: 120 }}
            aria-label="WebDAV username"
            value={webdavUser}
            onValueChange={setWebdavUser}
            placeholder="User"
          />
          <ObsidianGlassInput
            size="sm"
            clearable={false}
            type="password"
            style={{ width: 120 }}
            aria-label="WebDAV password"
            value={webdavPass}
            onValueChange={setWebdavPass}
            placeholder="Password"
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
          <ObsidianGlassInput
            size="sm"
            className="flex-1"
            aria-label="SMB Host or IP"
            value={smbHost}
            onValueChange={setSmbHost}
            placeholder="SMB Host / IP"
            spellCheck={false}
          />
          <ObsidianGlassInput
            size="sm"
            className="flex-1"
            aria-label="SMB Share Name"
            value={smbShare}
            onValueChange={setSmbShare}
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
          <p className={`auth-message ${status.ok ? "ok" : "err"}`}>
            {status.text}
          </p>
        )}
      </div>
    </ObsidianGlassCard>
  );
}
