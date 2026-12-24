#!/bin/zsh
# Збирає апку з підписом Apple і ставить на iPhone, підʼєднаний кабелем.
#   ./install-iphone.sh test    «Гроші тест», штучні дані
#   ./install-iphone.sh real    «Гроші», справжні дані
# Безкоштовний підпис діє 7 днів: потім запустити ще раз. Телефон має бути розблокований.
setopt pipefail
cd "${0:A:h}" || exit 1
case $1 in
  test) config=Debug;   id=ua.groshi.phone.test ;;
  real) config=Release; id=ua.groshi.phone ;;
  *) echo "вжиток: ./install-iphone.sh test|real"; exit 64 ;;
esac
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT

# Команда й телефон — лише під час запуску: у репозиторії їм не місце.
team=$(defaults export com.apple.dt.Xcode - | python3 -I -c '
import plistlib, sys
p = plistlib.loads(sys.stdin.buffer.read())
ids = {t["teamID"] for ts in (p.get("IDEProvisioningTeamByIdentifier") or {}).values() for t in ts}
print(ids.pop() if len(ids) == 1 else "")')
[[ -n $team ]] || { echo "СТОП: у Xcode немає команди або їх кілька (Settings → Accounts)"; exit 2 }

xcrun devicectl list devices --timeout 10 --json-output $tmp/list.json > /dev/null 2>&1
device=$(python3 -I -c '
import json, sys
def fits(d):
    h = d["hardwareProperties"]
    return h.get("reality") == "physical" and h.get("platform") == "iOS" and d["connectionProperties"].get("transportType") == "wired"
found = [d["hardwareProperties"]["udid"] for d in json.load(open(sys.argv[1]))["result"]["devices"] if fits(d)]
print(found[0] if len(found) == 1 else "")' $tmp/list.json)
[[ -n $device ]] || { echo "СТОП: не бачу рівно одного iPhone по кабелю"; exit 3 }

echo "чекаю на розблокований iPhone…"
ready=
for try in {1..${WAIT_TRIES:-60}}; do
  xcrun devicectl device info lockState --device $device --timeout 8 --json-output $tmp/lock.json > /dev/null 2>&1 &&
    [[ $(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["result"].get("passcodeRequired"))' $tmp/lock.json) == False ]] &&
    { ready=1; break }
  sleep 4
done
[[ -n $ready ]] || { echo "СТОП: телефон так і не розблоковано"; exit 4 }

echo "збираю…"
SIGN_TEAM=$team SIGN_DEVICE=$device ./build.sh device $config || exit 5
app=build/dd-iphoneos/Build/Products/$config-iphoneos/Groshi.app
# Профіль розробника сам додає get-task-allow, і CODE_SIGN_INJECT_BASE_ENTITLEMENTS = NO його не
# прибирає. Перепідписуємо тим самим сертифікатом без цього права: менше за профіль iOS дозволяє.
if [[ $1 == real ]]; then
  codesign -d --entitlements - --xml $app 2>/dev/null | python3 -I -c '
import plistlib, sys
rights = plistlib.loads(sys.stdin.buffer.read())
rights.pop("get-task-allow", None)
sys.stdout.buffer.write(plistlib.dumps(rights))' > $tmp/rights.plist || { echo "СТОП: права апки не прочитались"; exit 6 }
  codesign -d --extract-certificates=$tmp/cert $app 2>/dev/null
  signer=$(shasum -a 1 $tmp/cert0 2>/dev/null | cut -d' ' -f1)
  [[ -n $signer ]] || { echo "СТОП: не видно, чим підписано апку"; exit 6 }
  # Вивід codesign ховаємо: у ньому імʼя власника сертифіката.
  codesign --force --sign $signer --entitlements $tmp/rights.plist --generate-entitlement-der $app > /dev/null 2>&1 ||
    { echo "СТОП: не вдалося перепідписати"; exit 6 }
fi
codesign --verify --strict $app || { echo "СТОП: підпис недійсний"; exit 6 }
# Справжні гроші — лише в апці, яку не відкрити зневаджувачем; тестова може.
[[ $1 != real ]] || zsh ./check-debuggable.sh $app || exit 9

echo "ставлю…"
xcrun devicectl device install app --device $device --timeout 90 $app 2>&1 | grep -vE "databaseUUID|installationURL" | tail -6
(( pipestatus[1] == 0 )) || { echo "СТОП: не встановлено"; exit 7 }
echo "запускаю…"
xcrun devicectl device process launch --device $device --timeout 30 $id 2>&1 | tail -4
(( pipestatus[1] == 0 )) || { echo "ВСТАНОВЛЕНО, але не запустилось: можливо, на iPhone треба довіритись розробнику"; exit 8 }
echo "ГОТОВО"
