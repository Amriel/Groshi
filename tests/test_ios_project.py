"""Сторож проєкту iPhone: без слідів власника, бо апка тримає гроші."""
import plistlib
import re
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
IOS = ROOT / "mobile" / "ios"
PBXPROJ = IOS / "Groshi.xcodeproj" / "project.pbxproj"

# Журнал, буфер обміну, системні діалоги й шторки, скло й розмиття.
FORBIDDEN = ("print(", "NSLog", "os_log", "Logger(", "UIPasteboard", ".alert(", ".confirmationDialog(",
             ".sheet(", ".fullScreenCover(", "glassEffect", "Material",
             # Виносять суми з апки (копіювання, поширення, пошук) або лишають їх на диску.
             "textSelection", "ShareLink", "contextMenu", ".searchable", "AppStorage", "SceneStorage",
             "NSUserActivity")
SIMULATOR_ONLY = ("weak-simulator", "demoLedger")


def swift_files():
    return sorted((IOS / "App").rglob("*.swift"))


def outside_simulator(source, token):
    """Номери рядків із token, які компілятор бачить не лише для симулятора."""
    stack = []  # по прапорцю «ця гілка лише для симулятора» на кожен #if
    found = []
    for number, line in enumerate(source.splitlines(), 1):
        text = line.strip()
        if text.startswith("#if "):
            stack.append(text[4:].strip() == "targetEnvironment(simulator)")
        elif text.startswith(("#else", "#elseif")):
            stack[-1] = text.startswith("#elseif") and text[7:].strip() == "targetEnvironment(simulator)"
        elif text.startswith("#endif"):
            stack.pop()
        elif token in line and not any(stack):
            found.append(number)
    return found


def app_settings():
    """Налаштування апки за назвою конфігурації."""
    blocks = re.findall(r"isa = XCBuildConfiguration; name = (\w+); buildSettings = \{(.*?)\}; \};",
                        PBXPROJ.read_text(encoding="utf-8"), re.S)
    result = {}
    for name, body in blocks:
        pairs = dict(re.findall(r'(\w+) = "?([^";]*)"?;', body))
        if "GROSHI_PORT" in pairs:
            result[name] = pairs
    return result


class IosProject(unittest.TestCase):
    def test_project_has_no_team(self):
        values = re.findall(r'DEVELOPMENT_TEAM[^=\n]*=\s*"?([^";]*)"?;', PBXPROJ.read_text(encoding="utf-8"))
        self.assertEqual([v for v in values if v.strip()], [])

    def test_no_personal_xcode_files_in_git(self):
        tracked = subprocess.run(["git", "ls-files", "mobile"], cwd=ROOT, check=True,
                                 capture_output=True, text=True).stdout
        self.assertNotIn("xcuserdata", tracked)

    def test_plist_opens_no_doors(self):
        with (IOS / "Info.plist").open("rb") as file:
            plist = plistlib.load(file)
        for key in ("CFBundleURLTypes", "NSAppTransportSecurity", "UIBackgroundModes"):
            self.assertNotIn(key, plist)
        self.assertEqual(plist["GroshiPort"], "$(GROSHI_PORT)")
        self.assertEqual(plist["CFBundleDisplayName"], "$(GROSHI_NAME)")

    def test_two_builds_never_mix(self):
        settings = app_settings()
        expected = {
            "Debug": ("ua.groshi.phone.test", "Гроші тест", "47614"),
            "Release": ("ua.groshi.phone", "Гроші", "47613"),
        }
        actual = {name: (s["PRODUCT_BUNDLE_IDENTIFIER"], s["GROSHI_NAME"], s["GROSHI_PORT"])
                  for name, s in settings.items()}
        self.assertEqual(actual, expected)

    def test_release_app_lets_no_debugger_in(self):
        settings = app_settings()
        self.assertEqual(settings["Release"].get("CODE_SIGN_INJECT_BASE_ENTITLEMENTS"), "NO")
        # Debug без змін: інакше тести й зневадження на телефоні перестануть працювати.
        self.assertNotIn("CODE_SIGN_INJECT_BASE_ENTITLEMENTS", settings["Debug"])

    def test_key_keeps_the_strongest_guard(self):
        source = (IOS / "App" / "Guard" / "KeyVault.swift").read_text(encoding="utf-8")
        for token in (".biometryCurrentSet", "kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly"):
            self.assertTrue(outside_simulator(source, token), token)
        for weaker in (".biometryAny", ".userPresence", ".devicePasscode"):
            self.assertNotIn(weaker, source)

    def test_app_has_no_log_clipboard_or_system_dialogs(self):
        self.assertTrue(swift_files())
        for path in swift_files():
            source = path.read_text(encoding="utf-8")
            for token in FORBIDDEN:
                self.assertNotIn(token, source, f"{path.name}: {token}")

    def test_weak_key_and_demo_data_are_simulator_only(self):
        for path in swift_files():
            source = path.read_text(encoding="utf-8")
            for token in SIMULATOR_ONLY:
                self.assertEqual(outside_simulator(source, token), [], f"{path.name}: {token}")

    def test_the_guard_itself_sees_other_branches(self):
        source = "\n".join([
            "#if targetEnvironment(simulator)", "demoLedger", "#else", "demoLedger", "#endif",
            "#if !targetEnvironment(simulator)", "demoLedger", "#endif",
        ])
        self.assertEqual(outside_simulator(source, "demoLedger"), [4, 7])


if __name__ == "__main__":
    unittest.main()
