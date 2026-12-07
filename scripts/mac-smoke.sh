#!/usr/bin/env bash
# Installs the built .dmg on a throwaway Mac (the macOS runner) the way a user would, opens
# Sanctum and checks it stays up with a window on screen. Leaves what it saw in mac-smoke/.
set -euo pipefail

out="mac-smoke"
mkdir -p "$out"
dmg=$(ls src-tauri/target/release/bundle/dmg/*.dmg | head -n 1)
echo "Installer: $dmg ($(du -h "$dmg" | cut -f1))"

# Mount, copy to Applications, unmount: what dragging to the Applications folder does.
mount=$(hdiutil attach -nobrowse -readonly "$dmg" | awk -F'\t' '/\/Volumes\//{print $NF; exit}')
app=$(ls -d "$mount"/*.app | head -n 1)
cp -R "$app" /Applications/
hdiutil detach "$mount" -quiet
installed="/Applications/$(basename "$app")"

# Ad-hoc signed: the signature must hold together, or Apple Silicon won't run it at all.
codesign --verify --deep --strict "$installed"
codesign -dv "$installed" 2>&1 | grep -E "^(Identifier|Signature|TeamIdentifier)" | tee "$out/codesign.txt"
lipo -archs "$installed/Contents/MacOS/"* | tee "$out/archs.txt"

open "$installed"
for _ in $(seq 1 30); do
  pgrep -x sanctum > /dev/null && break
  sleep 1
done
pid=$(pgrep -x sanctum || true)
if [ -z "$pid" ]; then
  echo "::error::Sanctum didn't start"
  exit 1
fi

# Give it time to settle (database, tray, first window), then make sure it's still running.
sleep 20
if ! kill -0 "$pid" 2> /dev/null; then
  echo "::error::Sanctum quit within 20 seconds of opening"
  log show --last 2m --predicate 'process == "sanctum"' --style compact > "$out/log.txt" 2>&1 || true
  exit 1
fi

# Windows it has on screen. Owner names need no screen recording permission.
cat > "$out/windows.swift" << 'SWIFT'
import CoreGraphics
let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
for w in list where (w[kCGWindowOwnerName as String] as? String)?.lowercased() == "sanctum" {
  let b = w[kCGWindowBounds as String] as? [String: Any] ?? [:]
  print("window layer=\(w[kCGWindowLayer as String] ?? "?") bounds=\(b)")
}
SWIFT
swift "$out/windows.swift" | tee "$out/windows.txt"
screencapture -x "$out/screen.png" || echo "No screenshot (the runner has no screen to capture)"

ps -o pid,rss,%cpu,etime,command -p "$pid" | tee "$out/process.txt"
if ! grep -q "^window" "$out/windows.txt"; then
  echo "::error::Sanctum is running but has no window on screen"
  exit 1
fi
echo "Sanctum installed, opened and stayed up with a window."
