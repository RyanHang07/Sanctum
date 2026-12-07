import { useState, type ReactNode } from "react";
import { A } from "./nav";
import { DOWNLOAD, MAC_EARLY, MAC_FIRST_OPEN, MAC_PERMISSIONS, REPO, useReleases } from "./releases";
import { visitorPlatform, type Platform } from "./platform";
import { useTabTitle } from "../title";

// The downloads page (2026-12-06): Sanctum for Windows and for Mac, side by side, the one for
// this visitor's device first in line and marked. The Mac build is in testing until a release
// carries its .dmg, then early (v0.7.0, the first public Mac build): marked so, with who it runs
// on and what macOS asks until Apple signs it. Until GitHub answers, or when it can't be reached,
// the links go to the latest release on GitHub.

function Card({ os, here, name, needs, early = false, children }: { os: Platform; here: Platform; name: string; needs: string; early?: boolean; children: ReactNode }) {
  const suggested = os === here;
  return (
    <section className={`download-card ${suggested ? "suggested" : ""}`} aria-label={name} data-suggested={suggested || undefined}>
      <div className="download-card-head">
        <h2>{name}</h2>
        {early ? <span className="pill">Early</span> : null}
        {suggested ? <span className="pill">For this device</span> : null}
      </div>
      <p className="muted">{needs}</p>
      {children}
    </section>
  );
}

export function Downloads() {
  useTabTitle("Download");
  const releases = useReleases();
  const [here] = useState(visitorPlatform);
  const latest = releases.kind === "ready" ? releases.list[0] : undefined;
  const button = (os: Platform) => `button large ${os === here ? "primary" : "ghost"}`;

  let mac: ReactNode;
  if (latest?.mac) {
    mac = (
      <>
        <div className="row">
          <a className={button("mac")} href={latest.mac}>
            Download for Mac
          </a>
          <span className="small mono">{latest.tag}</span>
        </div>
        <p className="small">{MAC_EARLY}</p>
        <p className="small">{MAC_FIRST_OPEN}</p>
        <p className="small">{MAC_PERMISSIONS}</p>
      </>
    );
  } else if (latest) {
    mac = (
      <>
        <div className="row">
          <span className="pill">In testing</span>
        </div>
        <p className="small">Sanctum for Mac is in testing. It arrives here with a coming release.</p>
      </>
    );
  } else if (releases.kind === "offline") {
    mac = (
      <div className="row">
        <a className="button ghost large" href={DOWNLOAD}>
          Latest release on GitHub
        </a>
      </div>
    );
  } else {
    mac = <p className="small">Checking the latest release…</p>;
  }

  return (
    <div className="downloads">
      <div className="changelog-head">
        <h1 className="headline">Download Sanctum for your device.</h1>
        <p className="lede">Free and open source, built from the public code by GitHub Actions on every release.</p>
      </div>
      <div className={`download-cards ${here === "mac" ? "mac-first" : ""}`}>
        <Card os="windows" here={here} name="Windows" needs="Windows 10 and 11, 64-bit. Installs for your user only and updates itself.">
          <div className="row">
            <a className={button("windows")} href={latest?.installer ?? DOWNLOAD}>
              Download for Windows
            </a>
            {latest ? <span className="small mono">{latest.tag}</span> : null}
          </div>
          <p className="small">
            If Windows warns you, choose <strong>More info</strong>, then <strong>Run anyway</strong>.
          </p>
        </Card>
        <Card os="mac" here={here} name="Mac" needs="macOS 13.3 or later on Apple silicon, M1 and later." early={Boolean(latest?.mac)}>
          {mac}
        </Card>
      </div>
      {releases.kind === "offline" ? <p className="muted">Can't reach GitHub right now, so these links go to the latest release there.</p> : null}
      <p className="row download-links">
        <A className="more" href="/docs/install">
          How to install
        </A>
        <a className="more" href={`${REPO}/releases`}>
          All releases on GitHub
        </a>
      </p>
    </div>
  );
}
