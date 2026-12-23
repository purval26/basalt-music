const SINGLE_ARROW_RIGHT =
  "M1.8267,28.0396C0.8911,28.0396 0,27.3416 0,25.9752L0,8.0644C0,6.698 0.8911,6 1.8267,6C2.3614,6 2.8515,6.1782 3.4158,6.5198L18.0446,15C18.9505,15.5198 19.5149,16.0545 19.5149,17.0198C19.5149,17.9703 18.9505,18.5198 18.0446,19.0396L3.4158,27.5198C2.8515,27.8614 2.3614,28.0396 1.8267,28.0396Z";

const SINGLE_ARROW_LEFT =
  "M17.6881,28.0396C18.6238,28.0396 19.5149,27.3416 19.5149,25.9752L19.5149,8.0644C19.5149,6.698 18.6238,6 17.6881,6C17.1683,6 16.6782,6.1782 16.099,6.5198L1.4703,15C0.5644,15.5198 0,16.0545 0,17.0198C0,17.9703 0.5644,18.5198 1.4703,19.0396L16.099,27.5198C16.6782,27.8614 17.1683,28.0396 17.6881,28.0396Z";

export interface ObsidianSkipIconProps {
  direction: "prev" | "next";
  size?: number;
  /** Increment on click to trigger the 3-triangle conveyor + dock bounce animation */
  pulseKey?: number;
}

/**
 * Matches ObsidianSkipButton.kt + ic_player_single_arrow*.xml from reference-android.
 * Renders the double rounded-triangle skip glyph and plays the 3-triangle conveyor
 * + magnetic docking bounce animation whenever `pulseKey` increments.
 */
export function ObsidianSkipIcon({ direction, size = 38, pulseKey = 0 }: ObsidianSkipIconProps) {
  const isNext = direction === "next";
  const path = isNext ? SINGLE_ARROW_RIGHT : SINGLE_ARROW_LEFT;
  const triWidth = size * (19.5149 / 39);
  const triHeight = size * (34 / 39);
  const isAnimating = pulseKey > 0;

  return (
    <span
      className={`obs-skip-icon obs-skip-icon--${direction}`}
      style={{ width: `${size}px`, height: `${triHeight.toFixed(2)}px` }}
      aria-hidden="true"
    >
      <span key={pulseKey} className={`obs-skip-stage${isAnimating ? " is-animating" : ""}`}>
        {/* Exiting lead triangle (only visible during click animation) */}
        {isAnimating && (
          <svg
            className="obs-skip-tri obs-skip-tri--exit"
            width={triWidth}
            height={triHeight}
            viewBox="0 0 19.5149 34"
            fill="currentColor"
          >
            <path d={path} />
          </svg>
        )}

        {/* Traveling triangle (rests at slot 1 for next / slot 0 for prev) */}
        <svg
          className="obs-skip-tri obs-skip-tri--travel"
          width={triWidth}
          height={triHeight}
          viewBox="0 0 19.5149 34"
          fill="currentColor"
        >
          <path d={path} />
        </svg>

        {/* Entering / trailing triangle (rests at slot 0 for next / slot 1 for prev) */}
        <svg
          className="obs-skip-tri obs-skip-tri--enter"
          width={triWidth}
          height={triHeight}
          viewBox="0 0 19.5149 34"
          fill="currentColor"
        >
          <path d={path} />
        </svg>
      </span>
    </span>
  );
}
