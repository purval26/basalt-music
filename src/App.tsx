import { invoke } from "@tauri-apps/api/core";

export default function App() {
  const releaseWindow = () => void invoke("release_main_window");

  return (
    <main className="shell">
      <header className="titlebar" data-tauri-drag-region>
        <div className="brand" data-tauri-drag-region>
          <span className="brand-mark" aria-hidden="true">O</span>
          <span>OBSIDIAN</span>
        </div>
        <div className="window-actions">
          <button aria-label="Minimize to tray" title="Minimize to tray" onClick={releaseWindow}>−</button>
          <button className="close" aria-label="Close to tray" title="Close to tray" onClick={releaseWindow}>×</button>
        </div>
      </header>

      <section className="welcome">
        <div className="eyebrow">DESKTOP PLAYER</div>
        <h1>Obsidian Music</h1>
        <div className="engine-status">
          <span className="status-dot" />
          <span>Audio Engine: Idle</span>
        </div>
      </section>

      <footer>Milestone 1 · Desktop shell</footer>
    </main>
  );
}
