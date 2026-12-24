#!/bin/sh
# Offline Ubuntu QEMU only. Run the editor as a disposable unprivileged account.
set -eu
cd /gate
for file in *.deb; do dpkg-deb -x "$file" /; done
mkdir -p /var/lib/dbus /opt /dev/pts /dev/shm /run/user/1000 /home/test /tmp/.X11-unix
mount -t devpts devpts /dev/pts
mount -t tmpfs tmpfs /dev/shm
chmod 1777 /tmp /tmp/.X11-unix /dev/shm
echo 'test:x:1000:1000:Test:/home/test:/bin/bash' >>/etc/passwd
echo 'test:x:1000:' >>/etc/group
chown 1000:1000 /home/test /run/user/1000
chmod 700 /run/user/1000
export PATH=/usr/sbin:/usr/bin:/sbin:/bin
ldconfig
# LLDB connects to its debug server over loopback. The guest has no NIC.
python3.12 - <<'PY'
import fcntl, socket, struct
with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sock:
    fcntl.ioctl(sock, 0x8914, struct.pack("16sH22x", b"lo", 1))
PY
echo "127.0.0.1 localhost" >/etc/hosts
dbus-uuidgen --ensure
glib-compile-schemas /usr/share/glib-2.0/schemas
tar xzf code-linux.tar.gz -C /opt
chown root:root /opt/VSCode-linux-x64/chrome-sandbox
chmod 4755 /opt/VSCode-linux-x64/chrome-sandbox
cd /opt/VSCode-linux-x64
for exe in ./code /usr/bin/Xvfb /usr/lib/llvm-18/bin/lldb-dap; do
    echo "$exe"
    if ldd "$exe" | grep 'not found'; then exit 1; fi
    test -x "$exe"
done
export DISPLAY=:1
Xvfb :1 -screen 0 1366x768x24 -nolisten tcp >/tmp/display.log 2>&1 &
sleep 1
test -S /tmp/.X11-unix/X1 || { cat /tmp/display.log; exit 1; }
cd /gate
cat >/tmp/editor.sh <<'END'
set -eu
cd "$HOME"
export PYTHONPATH=/usr/lib/llvm-18/lib/python3.12/dist-packages:/usr/lib/python3/dist-packages
export LLDB_DEBUGSERVER_PATH=/usr/lib/llvm-18/bin/lldb-server
export LLDBDAP_LOG="$HOME/dap.log"
export LLDBVSCODE_LOG="$HOME/dap.log"
export USER=test LOGNAME=test XDG_RUNTIME_DIR=/run/user/1000 DISPLAY=:1
export TN_DAEMON=0 TN_RUNTIME_CACHE_DIR="$HOME/rt" TN_INCR_DIR="$HOME/incr"
export TN_VSCODE_INSTALLED_DIR="$HOME/extensions" TN_VSCODE_HOST_RESULT="$HOME/result.json"
export TYPEDNATIVE_TN="$HOME/profile/sdk/bin/tn" SHELL=/bin/bash
mkdir -p bin extensions data/User workspace harness out/host-test
cp /gate/index.js /gate/native.js /gate/journey.js out/host-test/
cp /gate/inlineLocals.js out/
cat >bin/code <<'CLI'
#!/bin/sh
exec /opt/VSCode-linux-x64/bin/code --user-data-dir "$HOME/data" --extensions-dir "$HOME/extensions" --disable-telemetry "$@"
CLI
chmod +x bin/code
export PATH="$HOME/profile/sdk/bin:$HOME/bin:/usr/lib/llvm-18/bin:/usr/bin:/bin"
echo '{"name":"journey","publisher":"local-tests","version":"0.0.1","engines":{"vscode":"^1.88.0"}}' >harness/package.json
echo '{"security.workspace.trust.enabled":false,"telemetry.telemetryLevel":"off","update.mode":"none","extensions.autoUpdate":false,"extensions.autoCheckUpdates":false,"workbench.startupEditor":"none","window.restoreWindows":"none"}' >data/User/settings.json
echo '{"folders":[{"path":"workspace"}],"settings":{"typednative.debugger.path":"/usr/lib/llvm-18/bin/lldb-dap","typednative.debugger.arrayFormatter":"on","typednative.tn.daemon":false}}' >app.code-workspace
/gate/test-manager install --offline /gate --version 0.0.2 --no-path --prefix "$HOME/profile"
tn sdk vscode --offline /gate
set -- "$HOME"/extensions/typednative.typednative-*
test "$#" = 1 && test -d "$1"
export TN_VSCODE_PACKAGE_ROOT="$1"
echo "I3 installed Linux VSIX"
status=0
timeout 210 /opt/VSCode-linux-x64/code "$HOME/app.code-workspace" --new-window \
    --skip-welcome --skip-release-notes --disable-workspace-trust --disable-updates \
    --disable-telemetry --disable-gpu --user-data-dir "$HOME/data" \
    --extensions-dir "$HOME/extensions" --extensionDevelopmentPath="$HOME/harness" \
    --extensionTestsPath="$HOME/out/host-test/journey.js" >host.log 2>&1 || status=$?
if test "$status" != 0; then
    grep -iE 'debug|error|lldb|fail' host.log | tail -14 | cut -c1-220
    tail -60 dap.log | cut -c1-260 || true
    find data/logs -iname '*typednative*' -print -exec tail -c 900 {} \;
    grep -riE 'lldb|typednative:|could not launch' data/logs | tail -12 | cut -c1-330
    find workspace -executable -type f | head
    /usr/lib/llvm-18/bin/lldb --batch -o 'script import lldb' -o 'target create /usr/bin/true' -o run || true
fi
cat result.json
echo
test "$status" = 0
grep -q '"passed": true' result.json
/gate/test-manager uninstall --prefix "$HOME/profile"
test ! -e "$HOME/profile"
echo TN_I3_EDITOR_PASS
END
setpriv --reuid=1000 --regid=1000 --clear-groups env HOME=/home/test dbus-run-session -- /bin/sh /tmp/editor.sh
