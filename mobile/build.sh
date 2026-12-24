#!/bin/zsh
# Rust → прив'язки Swift → xcodebuild без підпису Apple.
set -e
setopt pipefail
cd "${0:A:h}"

usage() { echo "вжиток: ./build.sh sim|device|test [Release]"; exit 64 }
action=$1
config=${2:-Debug}
[[ $config == (Debug|Release) ]] || usage
case $action in
  sim)    target=aarch64-apple-ios-sim; sdk=iphonesimulator; features=(--features demo) ;;
  test)   target=aarch64-apple-ios-sim; sdk=iphonesimulator; features=(--features demo)
          [[ $config == Debug ]] || { echo "test — лише Debug"; exit 64 } ;;
  # Без demo: штучні дані не мають потрапити в телефон.
  device) target=aarch64-apple-ios;     sdk=iphoneos;        features=() ;;
  *) usage ;;
esac
bindgen=bindgen
(( ${#features} )) && bindgen=bindgen,demo

(
  cd ffi
  IPHONEOS_DEPLOYMENT_TARGET=26.0 cargo build --release --locked --lib --target $target $features
  cargo build --release --locked --features $bindgen
  # Щоразу наново: привʼязки з іншими фічами кликали б те, чого в бібліотеці немає.
  rm -rf ../generated
  target/release/uniffi-bindgen generate --library target/$target/release/libgroshi_phone.a --language swift --out-dir ../generated
)

mkdir -p build
log=build/xc-$action-$config.log
dd=build/dd-$sdk
project=(-project ios/Groshi.xcodeproj -scheme Groshi -configuration $config -derivedDataPath $dd)

summary() {
  grep -E "(error|warning):|✘|Test run with|(BUILD|TEST) (SUCCEEDED|FAILED)" $log | sort -u | cut -c1-400 | tail -30 || true
}

if [[ $action == test ]]; then
  # SIM_TAG — свій симулятор для кожної робочої теки: дві теки разом вимикали б його одна одній.
  name="Groshi тест 375${SIM_TAG:+ $SIM_TAG}"
  udid=$(xcrun simctl list devices | grep -F "$name (" | head -1 | grep -oE '[0-9A-F-]{36}' || true)
  [[ -n $udid ]] || udid=$(xcrun simctl create "$name" com.apple.CoreSimulator.SimDeviceType.iPhone-SE-3rd-generation)
  # Вимикаємо лише свій симулятор: інші можуть бути чиїмись.
  trap 'xcrun simctl shutdown $udid 2>/dev/null || true' EXIT INT TERM
  xcrun simctl boot $udid 2>/dev/null || true
  xcrun simctl bootstatus $udid > /dev/null
  rc=0
  xcodebuild $project -destination "id=$udid" -parallel-testing-enabled NO test > $log 2>&1 || rc=$?
  summary
  (( rc == 0 )) || echo "СТОП: тести, код $rc, журнал mobile/$log"
  exit $rc
fi

if [[ $action == device ]]; then
  # Підпис задає install-iphone.sh: та сама перевірка збірки має пройти й підписана апка.
  if [[ -n $SIGN_TEAM ]]; then
    dest="id=$SIGN_DEVICE"
    sign=(-destination-timeout 45 -allowProvisioningUpdates -allowProvisioningDeviceRegistration DEVELOPMENT_TEAM=$SIGN_TEAM)
  else
    dest='generic/platform=iOS'; sign=(CODE_SIGNING_ALLOWED=NO)
  fi
else
  dest='generic/platform=iOS Simulator'; sign=()
fi
rc=0
xcodebuild $project -destination "$dest" $sign build > $log 2>&1 || rc=$?
summary
(( rc == 0 )) || { echo "СТОП: xcodebuild, код $rc, журнал mobile/$log"; exit $rc }
app=$dd/Build/Products/$config-$sdk/Groshi.app
echo "апка: mobile/$app"
[[ $action == device ]] || exit 0

# Пошук байтів, а не `strings`: той не бачить українських рядків узагалі.
# Шукаємо в усіх файлах апки: у Debug код лежить у Groshi.debug.dylib.
files=($app/**/*(.D))
found() { LC_ALL=C grep -a -q -F -e "$1" $files }

# Без контрольних слів «не знайдено» нічого не доводить.
# Один зі Swift кирилицею, один латиницею, один із Rust.
present=("Обличчя не впізнано" "groshi-keys-record" "не вдалося встановити захищений")
absent=("weak-simulator" "demo_phone" "groshi-rehearsal-ready" "Пекарня" "Супермаркет «Лан»" "Nordlys" "Глечик" "Lumen Studio" "Студія Схід" "Книгарня «Абзац»")
if [[ $config == Release ]]; then absent+=("groshi-shift"); else present+=("groshi-shift"); fi
bad=0
for word in $present; do
  found "$word" || { echo "СТОП: пошук не бачить контрольного слова «$word»"; bad=1 }
done
for word in $absent; do
  if found "$word"; then echo "СТОП: у збірці для телефона є «$word»"; bad=1; fi
done
(( bad == 0 )) && echo "перевірка збірки: ${#files} файлів, зайвого немає (${#absent} слів), контрольні знайдено (${#present})"
exit $bad
