import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
// @ts-expect-error: a plain .mjs script, no types
import { sectionFor } from "./release-notes.mjs";

// The build and release pipeline: the workflows use actions that run on Node 24,
// a tag builds a signed, checked release, and every place that names the version agrees.

const root = join(__dirname, "..");
// Windows checkouts get CRLF line ends.
const read = (p: string) => readFileSync(join(root, p), "utf8").replace(/\r\n/g, "\n");
const dir = ".github/workflows";
const workflows = Object.fromEntries(readdirSync(join(root, dir)).filter((f) => f.endsWith(".yml")).map((f) => [f, read(`${dir}/${f}`)]));

/** `uses: owner/name@ref` lines, in order. */
const uses = (yml: string) => [...yml.matchAll(/uses:\s*([\w.-]+\/[\w.-]+)@([\w.-]+)/g)].map((m) => ({ action: m[1]!.toLowerCase(), ref: m[2]! }));

/** Each action's first major on Node 24 (GitHub removed Node 20 from its runners on 2026-09-23). */
const NODE24: Record<string, number> = {
  "actions/checkout": 5,
  "actions/setup-node": 5,
  "actions/upload-artifact": 6,
  "swatinem/rust-cache": 2,
  "tauri-apps/tauri-action": 1,
};
/** Not JavaScript actions, so no Node version to keep up with. */
const COMPOSITE = new Set(["dtolnay/rust-toolchain"]);

describe("workflows", () => {
  it("has the four workflows", () => {
    expect(Object.keys(workflows).sort()).toEqual(["ci.yml", "mac-test.yml", "macos.yml", "release.yml"]);
  });

  it("uses only actions on Node 24, and a new action has to be added here first", () => {
    for (const [file, yml] of Object.entries(workflows)) {
      for (const { action, ref } of uses(yml)) {
        if (COMPOSITE.has(action)) continue;
        expect(NODE24, `${file}: ${action} isn't known; add its Node 24 major`).toHaveProperty([action]);
        const major = Number(/^v(\d+)/.exec(ref)?.[1]);
        expect(major, `${file}: ${action}@${ref}`).toBeGreaterThanOrEqual(NODE24[action]!);
      }
    }
  });

  it("pins each action to a major, not a branch, so a push upstream can't change a build", () => {
    for (const [file, yml] of Object.entries(workflows)) {
      for (const { action, ref } of uses(yml)) if (!COMPOSITE.has(action)) expect(ref, `${file}: ${action}`).toMatch(/^v\d+$/);
    }
  });

  it("CI and macOS run the type check or Rust check, both test suites, with the partner site's dependencies", () => {
    expect(workflows["ci.yml"]).toMatch(/run: npm run typecheck/);
    expect(workflows["macos.yml"]).toMatch(/cargo check/);
    for (const f of ["ci.yml", "macos.yml", "release.yml"]) {
      expect(workflows[f], f).toMatch(/run: npm ci\n/);
      expect(workflows[f], f).toMatch(/run: npm ci --prefix partner/);
      expect(workflows[f], f).toMatch(/run: npm test/);
    }
    for (const f of ["ci.yml", "macos.yml"]) expect(workflows[f], f).toMatch(/cargo test --manifest-path src-tauri\/Cargo\.toml --lib/);
  });

  it("CI checks the window bundle after the unit tests", () => {
    const ci = workflows["ci.yml"];
    expect(ci.indexOf("run: node scripts/bundle-check.mjs")).toBeGreaterThan(ci.indexOf("run: npm test"));
  });

  it("CI runs the end-to-end tests after the unit tests", () => {
    const ci = workflows["ci.yml"];
    expect(ci.indexOf("run: npx playwright test")).toBeGreaterThan(ci.indexOf("run: npm test"));
  });

  it("CI and macOS can be run by hand on any branch", () => {
    for (const f of ["ci.yml", "macos.yml"]) expect(workflows[f], f).toMatch(/^\s+workflow_dispatch:/m);
  });
});

describe("the release workflow", () => {
  const yml = workflows["release.yml"]!;
  const at = (s: string, from = 0) => {
    const i = yml.indexOf(s, from);
    expect(i, s).toBeGreaterThan(-1);
    return i;
  };
  /** One job's text, from its `name:` line to the next job. */
  const job = (name: string) => {
    const start = at(`\n  ${name}:\n`);
    const next = yml.slice(start + 1).search(/\n {2}[a-z-]+:\n/);
    return next < 0 ? yml.slice(start) : yml.slice(start, start + 1 + next);
  };

  it("publishes for a v* tag, and a run by hand is a draft under a test- tag that can't publish", () => {
    expect(yml).toMatch(/push:\n\s+tags: \["v\*"\]/);
    expect(yml).toMatch(/^\s+workflow_dispatch:/m);
    expect(yml).not.toMatch(/^\s+(pull_request|branches):/m);
    expect(yml).toMatch(/echo "tag=test-\$\{\{ github\.run_number \}\}"/);
    expect("test-17").not.toMatch(/^v/);
  });

  it("starts the release as a draft, so a half-built one is never served", () => {
    const draft = job("draft");
    expect(draft).toMatch(/scripts\/release-notes\.mjs/);
    // Made through the API, which answers with its id (a new draft can take a moment to list).
    expect(draft).toMatch(/gh api "repos\/\$\{\{ github\.repository \}\}\/releases" -f tag_name="\$tag"/);
    expect(draft).toMatch(/-F draft=true/);
    expect(draft).toMatch(/--jq \.id\)/);
    expect(draft).not.toMatch(/releases\?per_page/);
    expect(draft).not.toMatch(/macos|tauri-action/);
  });

  it("builds Windows, then the Mac, into that draft", () => {
    const win = job("windows");
    const mac = job("mac");
    expect(win).toMatch(/runs-on: windows-latest/);
    expect(mac).toMatch(/runs-on: macos-latest/);
    // latest.json is read, added to and written back by each build: one at a time.
    expect(mac).toMatch(/needs: \[draft, windows\]/);
    for (const j of [win, mac]) {
      expect(j).toMatch(/run: npm test/);
      expect(j).toMatch(/releaseId: \$\{\{ needs\.draft\.outputs\.id \}\}/);
      expect(j).toMatch(/uploadUpdaterJson: true/);
      expect(j.indexOf("run: npm test")).toBeLessThan(j.indexOf("tauri-apps/tauri-action@"));
      expect(j).not.toMatch(/releaseDraft: false/);
    }
    expect(mac).toMatch(/args: --bundles app,dmg --config \{"bundle":\{"createUpdaterArtifacts":true\}\}/);
  });

  it("checks both platforms' updates before it publishes, and only a tag publishes", () => {
    const pub = job("publish");
    expect(pub).toMatch(/needs: \[draft, windows, mac\]/);
    expect(pub).toMatch(/--platform windows-x86_64,darwin-aarch64/);
    const check = at("scripts/verify-update.mjs", at("\n  publish:\n"));
    const publish = at("Publish the release", check);
    expect(yml.slice(publish)).toMatch(/if: needs\.draft\.outputs\.publish == 'true'/);
    expect(yml.slice(publish)).toMatch(/-F draft=false/);
    // Then once more as installed copies read it: the public endpoint.
    expect(yml.indexOf("scripts/verify-update.mjs", publish)).toBeGreaterThan(publish);
  });

  it("gives both checks the token, so the release list isn't refused (v0.5.5's check got a 403)", () => {
    const steps = job("publish").split(/\n {6}- name: /).filter((s) => s.includes("scripts/verify-update.mjs"));
    expect(steps).toHaveLength(2);
    for (const s of steps) expect(s).toMatch(/GITHUB_TOKEN: \$\{\{ secrets\.GITHUB_TOKEN \}\}/);
  });

  it("only ever deletes a draft from a run by hand, and keeps a failed one", () => {
    const step = yml.slice(at("Remove the test draft"));
    expect(step).toMatch(/if: needs\.draft\.outputs\.publish != 'true'/);
    expect(step).not.toMatch(/always\(\)/);
  });

  it("uses tauri-action v1's names, not v0's", () => {
    expect(yml).toMatch(/uploadUpdaterJson: true/);
    for (const old of ["includeUpdaterJson", "includeRelease", "includeDebug", "assetNamePattern", "updaterJsonKeepUniversal"]) {
      expect(yml, old).not.toMatch(new RegExp(`^\s+${old}:`, "m"));
    }
  });

  it("signs updates with the secret key and builds the update files", () => {
    for (const j of [job("windows"), job("mac")]) {
      expect(j).toMatch(/TAURI_SIGNING_PRIVATE_KEY: \$\{\{ secrets\.TAURI_SIGNING_PRIVATE_KEY \}\}/);
      expect(j).toMatch(/TAURI_SIGNING_PRIVATE_KEY_PASSWORD: \$\{\{ secrets\.TAURI_SIGNING_PRIVATE_KEY_PASSWORD \}\}/);
      expect(j).toMatch(/createUpdaterArtifacts":true/);
    }
  });

  it("can write releases and nothing else", () => {
    expect(yml).toMatch(/permissions:\n\s+contents: write\n/);
  });

  it("keeps secrets out of the build's command line", () => {
    for (let i = yml.indexOf("args:"); i >= 0; i = yml.indexOf("args:", i + 1)) {
      expect(yml.slice(i, i + 200).split("\n")[0]).not.toMatch(/secrets\./);
    }
  });
});

describe("the Mac test build", () => {
  const yml = workflows["mac-test.yml"]!;
  const smoke = read("scripts/mac-smoke.sh");
  const at = (s: string) => {
    const i = yml.indexOf(s);
    expect(i, s).toBeGreaterThan(-1);
    return i;
  };

  it("runs only by hand, on a Mac, as a draft under a mac-test- tag that can't publish", () => {
    expect(yml).toMatch(/^on:\n\s+workflow_dispatch:\n\n/m);
    expect(yml).not.toMatch(/^\s+(push|pull_request|tags):/m);
    expect(yml).toMatch(/runs-on: macos-latest/);
    expect(yml).toMatch(/echo "tag=mac-test-\$\{\{ github\.run_number \}\}"/);
    expect(yml).toMatch(/releaseDraft: true/);
    expect("mac-test-3").not.toMatch(/^v/);
  });

  it("builds the .app and .dmg with signed update files", () => {
    expect(yml).toMatch(/args: --bundles app,dmg --config \{"bundle":\{"createUpdaterArtifacts":true\}\}/);
    expect(yml).toMatch(/TAURI_SIGNING_PRIVATE_KEY: \$\{\{ secrets\.TAURI_SIGNING_PRIVATE_KEY \}\}/);
    expect(yml).toMatch(/uploadUpdaterJson: true/);
    expect(yml.slice(at("args:"), at("args:") + 200).split("\n")[0]).not.toMatch(/secrets\./);
  });

  it("builds, checks the Mac update, installs and opens it, then always removes the draft", () => {
    const order = [at("tauri-apps/tauri-action@"), at("--platform darwin-aarch64"), at("scripts/mac-smoke.sh"), at("Remove the test draft")];
    expect([...order].sort((a, b) => a - b)).toEqual(order);
    expect(yml.slice(at("Remove the test draft"))).toMatch(/if: always\(\) && steps\.release\.outputs\.releaseId != ''/);
  });

  it("the smoke test installs from the .dmg, checks the signature, and needs a window that stays up", () => {
    expect(smoke).toMatch(/hdiutil attach/);
    expect(smoke).toMatch(/cp -R "\$app" \/Applications\//);
    expect(smoke).toMatch(/codesign --verify --deep --strict/);
    expect(smoke).toMatch(/kill -0 "\$pid"/);
    expect(smoke).toMatch(/no window on screen/);
  });
});

describe("one version everywhere", () => {
  const json = (p: string) => JSON.parse(read(p));
  const version = json("package.json").version as string;

  it("package.json, the lockfile, Tauri, Cargo, and the extension agree", () => {
    expect(version).toMatch(/^\d+\.\d+\.\d+$/);
    const lock = json("package-lock.json");
    expect(lock.version).toBe(version);
    expect(lock.packages[""].version).toBe(version);
    expect(json("src-tauri/tauri.conf.json").version).toBe(version);
    expect(/^version = "([^"]+)"/m.exec(read("src-tauri/Cargo.toml"))?.[1]).toBe(version);
    expect(/name = "sanctum"\r?\nversion = "([^"]+)"/.exec(read("src-tauri/Cargo.lock"))?.[1]).toBe(version);
    expect(json("extension/manifest.json").version).toBe(version);
  });

  it("the README names it as the current version", () => {
    expect(read("README.md")).toContain(`(currently ${version})`);
  });

  it("the changelog has its section, so a test run and its tag both get release notes", () => {
    const section = sectionFor(read("CHANGELOG.md"), `v${version}`);
    expect(section, `CHANGELOG.md has no "## v${version}" section`).toBeTruthy();
  });
});
