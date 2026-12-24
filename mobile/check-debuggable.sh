#!/bin/zsh
# Чи пустить підписана апка зневаджувач до своєї памʼяті (право get-task-allow).
#   ./check-debuggable.sh <шлях до .app чи програми>
# Код 0 — права прочитано й зневаджувач не пустить; 9 — пустить або права не прочитались.
[[ -n $1 ]] || { echo "вжиток: ./check-debuggable.sh <апка>"; exit 64 }
codesign -d --entitlements - --xml "$1" 2>/dev/null | python3 -I -c '
import plistlib, sys
try:
    rights = plistlib.loads(sys.stdin.buffer.read())
    allowed = rights.get("get-task-allow", False)
except Exception:
    print("СТОП: права апки не прочитались: не доведено, що зневаджувач її не відкриє")
    sys.exit(9)
if allowed:
    print("СТОП: апка пускає зневаджувач (get-task-allow): ключ і суми можна прочитати з памʼяті")
    sys.exit(9)
print("зневаджувач апку не відкриє")'
(( pipestatus[2] == 0 )) || exit 9
