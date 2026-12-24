//! Чия це збірка. Окремо від `phone/`: назва сервісу сховища ключів потрібна й у Windows.

/// Тестова збірка не бачить справжніх токенів і не займає порт справжньої.
pub struct Profile {
    pub service: &'static str,
    // Порт і `real` читає слухач телефона, а він є лише на macOS.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub port: u16,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub real: bool,
}

/// Справжнім є лише точний ідентифікатор: усе незнайоме вважається тестовим,
/// щоб помилка в налаштуваннях збірки не відкрила їй справжні ключі.
pub fn profile(identifier: &str) -> Profile {
    if identifier == "ua.groshi.desktop" {
        Profile {
            service: "Groshi",
            port: 47613,
            real: true,
        }
    } else {
        Profile {
            service: "Groshi-test",
            port: 47614,
            real: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(identifier: &str) -> (&'static str, u16, bool) {
        let p = profile(identifier);
        (p.service, p.port, p.real)
    }

    #[test]
    fn only_the_real_identifier_gets_the_real_keychain() {
        assert_eq!(parts("ua.groshi.desktop"), ("Groshi", 47613, true));
        for other in [
            "ua.groshi.desktop.test",
            "ua.groshi.Desktop",
            "ua.groshi.desktop ",
            "ua.groshi",
            "",
        ] {
            assert_eq!(parts(other), ("Groshi-test", 47614, false), "{other:?}");
        }
    }

    // Зміна ідентифікатора збірки мовчки «загубила» б наявні токени власника.
    #[test]
    fn shipped_config_identifier_is_the_real_one() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(
            profile(conf["identifier"].as_str().unwrap()).service,
            "Groshi"
        );
    }
}
