@echo off
rem Runs inside Windows Sandbox at sign-in (the .wsb file's LogonCommand), as its administrator:
rem forwards 127.0.0.1:55321 to the computer running the local stack, installs WebView2 (Windows
rem 10's Sandbox has none, and the app's quiet install doesn't add it), installs the test build
rem quietly for this user, then opens it.
set /p HOSTIP=<"C:\synctest\host-address.txt"
netsh interface portproxy add v4tov4 listenaddress=127.0.0.1 listenport=55321 connectaddress=%HOSTIP% connectport=55321
curl.exe -sSL -o "%TEMP%\MicrosoftEdgeWebview2Setup.exe" "https://go.microsoft.com/fwlink/p/?LinkId=2124703"
start /wait "" "%TEMP%\MicrosoftEdgeWebview2Setup.exe" /silent /install
rem start /wait: cmd doesn't wait for an installer otherwise, and the app would open mid-install.
start /wait "" "C:\synctest\Sanctum-sync-test-setup.exe" /S
start "" "%APPDATA%\Microsoft\Windows\Start Menu\Programs\Sanctum Sync Test.lnk"
