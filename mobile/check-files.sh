#!/bin/zsh
# Що тестова апка лишила на диску iPhone: шукає назви й суми відкритим текстом і
# робить PNG із картинок перемикача апок. Телефон на кабелі, розблокований.
#   ./check-files.sh ["ще слово" …]    наприклад, капітал, який видно на екрані
# Лише «Гроші тест» зі штучними даними: справжні гроші на диск Mac не копіюємо.
cd "${0:A:h}" || exit 1
id=ua.groshi.phone.test
out=build/phone-files
rm -rf $out; mkdir -p $out/app

xcrun devicectl list devices --timeout 10 --json-output $out/list.json > /dev/null 2>&1
device=$(python3 -I -c '
import json, sys
found = [d["hardwareProperties"]["udid"] for d in json.load(open(sys.argv[1]))["result"]["devices"]
         if d["hardwareProperties"].get("reality") == "physical" and d["hardwareProperties"].get("platform") == "iOS"]
print(found[0] if len(found) == 1 else "")' $out/list.json)
rm -f $out/list.json
[[ -n $device ]] || { echo "СТОП: не бачу рівно одного iPhone"; exit 2 }
xcrun devicectl device copy from --device $device --domain-type appDataContainer --domain-identifier $id \
  --source / --destination $out/app --timeout 60 > /dev/null 2>&1 || { echo "СТОП: файли не скопійовано"; exit 3 }

python3 -I - $out/app "$@" <<'PY'
import pathlib, sys
root, extra = pathlib.Path(sys.argv[1]), sys.argv[2:]
files = [p for p in root.rglob("*") if p.is_file()]
# Слова з tests/helpers/phone-data.mjs і початок рядка з QR.
words = ["Крамниця", "Ноутбук давній", "Пекарня", "Монітор", "Студія Тест", "Lumen Test", "Хмарне сховище", "GROSHI1", *extra]
# Налаштування iOS зберігають кирилицю двобайтно: пошук лише UTF-8 її не побачив би.
def forms(word):
    spaced = {word, word.replace(" ", "\u202f"), word.replace(" ", "\u00a0"), word.replace(" ", "")}
    return {w.encode(code) for w in spaced for code in ("utf-8", "utf-16-le", "utf-16-be")}
data = {p: p.read_bytes() for p in files}
print(f"файлів: {len(files)}")
for p in sorted(files):
    print(f"  {len(data[p]):>9}  {p.relative_to(root)}")
# Без контрольного слова «не знайдено» нічого не доводить. Апка сама пише його
# у файл flags/installed.
if not any(b"installed" in body for body in data.values()):
    print("СТОП: не видно навіть власної ознаки встановлення, перевірка нічого не доводить"); sys.exit(4)
bad = 0
for word in words:
    for p, body in data.items():
        if any(form in body for form in forms(word)):
            print(f"ВИТІК: «{word}» у {p.relative_to(root)}"); bad = 1
print("відкритого тексту немає" if not bad else "СТОП: є відкритий текст")
sys.exit(bad)
PY
rc=$?

tool=build/switcher-picture
[[ $tool -nt tools/switcher-picture.swift ]] || swiftc -O tools/switcher-picture.swift -o $tool || exit 5
count=0
for file in $out/app/**/*.ktx(.N); do
  count=$((count + 1))
  $tool $file $out/$count.png && echo "картинка перемикача: mobile/$out/$count.png, $(stat -f %Sm -t '%d.%m %H:%M:%S' $file)"
done
echo "картинок перемикача: $count"
exit $rc
