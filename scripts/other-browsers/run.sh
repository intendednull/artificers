#!/usr/bin/env bash
set -euo pipefail
mkdir -p pictures
case "$BROWSER" in
  firefox|chromium)
    export DISPLAY=:99 LIBGL_ALWAYS_SOFTWARE=1
    "$XVFB" :99 -screen 0 1600x1000x24 -ac -nolisten tcp &
    if [[ $BROWSER == firefox ]]; then
      nix shell --inputs-from . nixpkgs#firefox nixpkgs#geckodriver -c geckodriver --port 4444 > pictures/driver.log 2>&1 &
    else
      nix shell --inputs-from . nixpkgs#chromium nixpkgs#chromedriver -c chromedriver --port=4444 > pictures/driver.log 2>&1 &
    fi
    ;;
  safari|ios)
    osascript -e 'set volume with output muted'
    sudo safaridriver --enable
    if [[ $BROWSER == ios ]]; then
      UDID=$(xcrun simctl list devices available -j | python3 -c 'import json,sys
print(next(d["udid"] for k,v in sorted(json.load(sys.stdin)["devices"].items(), reverse=True) if "iOS" in k for d in v if d["name"].startswith("iPhone")))')
      export UDID
      xcrun simctl bootstatus "$UDID" -b
      open -a Simulator --args -CurrentDeviceUDID "$UDID"
      xcrun simctl spawn "$UDID" defaults write com.apple.mobilesafari AllowRemoteAutomation -bool YES
      xcrun simctl spawn "$UDID" defaults write com.apple.webinspectord RemoteAutomationEnabled -bool YES
      xcrun simctl spawn "$UDID" defaults write com.apple.Preferences ConnectHardwareKeyboard -bool NO
      sleep 3
      osascript -e 'tell application "System Events" to keystroke (ASCII character 28) using command down' || true
    fi
    safaridriver -p 4444 > pictures/driver.log 2>&1 &
    ;;
esac
driver=$!
trap 'kill "$driver" 2>/dev/null || true' EXIT
for i in {1..180}; do
  curl -sf http://127.0.0.1:4444/status >/dev/null && break
  kill -0 "$driver" || { tail pictures/driver.log; exit 1; }
  sleep 1
done
python3 -m http.server 18080 --bind 127.0.0.1 --directory out/dist >/dev/null 2>&1 &
sleep 1
node scripts/other-browsers/walk.mjs | tee pictures/report.txt
