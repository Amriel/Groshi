#!/bin/zsh
# Знімки екранів на штучних даних: ширини 375 і 440 pt, обидві теми, два шрифти.
#   ./shots.sh [екран…]   home ops pays port bills settings wipe lock pair scan code confirm gone
# SHOT_ARGS="-sheet period" (або periodMonths, -period custom, -cat Кафе) SHOT_TAG=period — вибір періоду;
# SHOT_ARGS="-demo edge -scroll end" SHOT_TAG=edge — інший стан; SHOT_WIDTHS, SHOT_THEMES,
# SHOT_FONTS звужують сітку; SHOT_NOBUILD=1 бере вже зібрану апку; SIM_TAG — див. build.sh.
set -e
setopt pipefail
cd "${0:A:h}"

screens=("$@")
(( ${#screens} )) || screens=(home settings lock pair code confirm gone)
widths=(${=SHOT_WIDTHS:-375 440})
themes=(${=SHOT_THEMES:-dark light})
fonts=(${=SHOT_FONTS:-large accessibility-extra-extra-extra-large})
extra=(${=SHOT_ARGS:-})
tag=${SHOT_TAG:+-$SHOT_TAG}

[[ -n $SHOT_NOBUILD ]] || ./build.sh sim
app=build/dd-iphonesimulator/Build/Products/Debug-iphonesimulator/Groshi.app
id=ua.groshi.phone.test
out=../.test-artifacts/phone-shots
mkdir -p $out

udid=
# Вимикаємо лише свій симулятор: інші можуть бути чиїмись.
stop() { [[ -z $udid ]] || xcrun simctl shutdown $udid 2>/dev/null || true; udid= }
trap stop EXIT
trap 'exit 130' INT TERM

for width in $widths; do
  case $width in
    375) type=iPhone-SE-3rd-generation ;;
    440) type=iPhone-18-Pro-Max ;;
    *) echo "ширини лише 375 і 440"; exit 64 ;;
  esac
  name="Groshi тест $width${SIM_TAG:+ $SIM_TAG}"
  udid=$(xcrun simctl list devices | grep -F "$name (" | head -1 | grep -oE '[0-9A-F-]{36}' || true)
  [[ -n $udid ]] || udid=$(xcrun simctl create "$name" com.apple.CoreSimulator.SimDeviceType.$type)
  xcrun simctl boot $udid 2>/dev/null || true
  xcrun simctl bootstatus $udid > /dev/null
  xcrun simctl status_bar $udid override --time 09:41 --batteryLevel 100 --batteryState discharging > /dev/null
  xcrun simctl install $udid $app
  ready=$(xcrun simctl get_app_container $udid $id data)/tmp/groshi-rehearsal-ready
  for theme in $themes; do
    xcrun simctl ui $udid appearance $theme
    for font in $fonts; do
      xcrun simctl ui $udid content_size $font
      for screen in $screens; do
        rm -f $ready
        xcrun simctl launch --terminate-running-process $udid $id \
          -screen $screen -theme $theme $extra > /dev/null
        tries=0
        until [[ -f $ready ]]; do
          (( ++tries < 200 )) || { echo "СТОП: екран $screen не зʼявився"; exit 1 }
          sleep 0.1
        done
        file=$width-$theme-$font-$screen$tag.png
        xcrun simctl io $udid screenshot $out/$file > /dev/null 2>&1
        echo $file
      done
    done
  done
  xcrun simctl ui $udid content_size large
  stop
done
