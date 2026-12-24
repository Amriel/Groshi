//! Форма рахунку: підставлення, три валюти, неоплачені, захист від подвоєння.

use phone_core::{Ccy, Change, Format, InvoiceDraft, Outcome, Prices, Receipt, Refusal, Row, Unit};
use serde_json::Value;

use super::drafts::{drafts, ledger, restarted, snap, KEY, NOW};
use super::*;
use crate::draft::outbox::{Reply, Request, SentKind};
use crate::draft::view::dollars;
use crate::draft::EstimateField;
use crate::invoice::{
    InvoiceCurrency as Cur, InvoiceField as F, InvoiceFormView, InvoiceFormat, PriceKind,
};
use crate::money::{sum, Cents, Tone};

/// Проєкт без неоплаченого й без запису клієнта.
const FREE: &str = "p1797000000030";

fn command(request: &Request) -> InvoiceDraft {
    match &request.order.change {
        Change::InvoiceCreate(i) => i.clone(),
        other => panic!("{other:?}"),
    }
}

fn form(key: &str) -> Arc<InvoiceForm> {
    drafts()
        .invoice_form(ledger(snap()), key.into(), NOW)
        .unwrap()
}

fn total(view: &InvoiceFormView) -> String {
    view.total.as_ref().unwrap().text.clone()
}

fn money(v: f64, ccy: &str) -> String {
    sum(v, ccy, Cents::Present, false, Tone::Plain).text
}

#[test]
fn fields_come_from_the_client_and_stay_null_when_untouched() {
    let f = form(KEY);
    let view = f.view();
    assert_eq!(view.no.text, "INV-2026-043");
    assert_eq!(view.date.text, "22.12.2026");
    assert_eq!(view.profile.as_deref(), Some("Гривневий, основний"));
    assert_eq!(view.cname.text, "ТОВ «Студія Схід»");
    assert_eq!(
        (view.currency, view.format),
        (Cur::Uah, InvoiceFormat::ActUa)
    );
    assert_eq!(view.formats.len(), 6);
    assert_eq!(view.price_choices[1].label, "З податком (+6\u{a0}%)");
    assert_eq!(view.net.as_ref().unwrap().text, money(2700.0 * 41.5, "UAH"));
    assert_eq!(
        view.with_tax.as_ref().unwrap().text,
        money(2862.0 * 41.5, "UAH")
    );
    // Є неоплачений: без відповіді виставити не можна.
    let question = view.open_question.unwrap();
    assert!(
        question.text.text.contains("2026-038 на") && !question.text.hidden.contains("27\u{a0}500")
    );
    assert!(!view.can_issue && f.prepare().is_err());
    assert!(f.set_replace(true).can_issue);
    let i = command(&f.prepare().unwrap().request);
    assert_eq!(
        (i.cname, i.creg, i.caddr, i.agr, i.agrd),
        (None, None, None, None, None)
    );
    assert_eq!(
        (i.replace, i.open.len(), i.no.as_str()),
        (true, 1, "INV-2026-043")
    );
    assert_eq!(
        (i.date.as_str(), i.ccy, i.eur, i.format, i.prices),
        ("2026-12-22", Ccy::Uah, None, Format::ActUa, Prices::Net)
    );
    assert_eq!(i.mark, "9f2c4a7e1b3d5608");
}

#[test]
fn masked_requisites_are_shown_locked_and_sent_as_null() {
    let mut s = snap();
    s.clients[0].reg = "••••5678".into();
    s.clients[0].masked = vec!["reg".into()];
    let d = drafts();
    let f = d.clone().invoice_form(ledger(s), KEY.into(), NOW).unwrap();
    f.set_replace(false);
    let view = f.set_text(F::Creg, "1".into());
    assert!(view.creg.locked && view.creg.text == "••••5678" && !view.caddr.locked);
    f.set_text(F::Caddr, "нова адреса".into());
    let out = f.prepare().unwrap();
    let i = command(&out.request);
    assert_eq!(
        (i.creg, i.caddr.as_deref(), i.replace),
        (None, Some("нова адреса"), false)
    );
    // Команда не пішла, тож наступна вже інша. Набрав те саме назад — знову
    // «без змін».
    d.state()
        .finish(&out.request, Reply::NotSent("немає мережі"));
    f.set_text(F::Caddr, "м. Львів, вул. Вигадана, 7".into());
    assert_eq!(command(&f.prepare().unwrap().request).caddr, None);
}

#[test]
fn a_new_client_sends_every_field() {
    let f = form(FREE);
    let view = f.view();
    assert_eq!(
        (view.cname.text.as_str(), view.currency),
        ("Lumen Studio", Cur::Usd)
    );
    assert!(view.open_question.is_none() && view.can_issue);
    let d = drafts();
    let sent = d
        .clone()
        .invoice_form(ledger(snap()), FREE.into(), NOW)
        .unwrap();
    let i = command(&sent.prepare().unwrap().request);
    assert_eq!(i.cname.as_deref(), Some("Lumen Studio"));
    assert_eq!(
        (i.creg.as_deref(), i.caddr.as_deref(), i.replace),
        (Some(""), Some(""), false)
    );
    assert!(!f.set_text(F::Cname, String::new()).can_issue);
    assert!(f.view().cname.error.is_some());
    for (date, ok) in [
        ("31.02.2026", false),
        ("5.1.2027", true),
        ("2027-01-05", true),
        ("вчора", false),
    ] {
        assert_eq!(
            f.set_text(F::Date, date.into()).date.error.is_none(),
            ok,
            "{date}"
        );
    }
    assert!(f.set_text(F::No, String::new()).no.error.is_some());
}

#[test]
fn three_currencies_and_a_missing_rate() {
    let f = form(FREE);
    assert_eq!(total(&f.view()), dollars(1230.0).text);
    assert_eq!(
        total(&f.set_prices(PriceKind::WithTax)),
        dollars(1303.8).text
    );
    assert_eq!(
        total(&f.set_currency(Cur::Uah)),
        money(1303.8 * 48.5, "UAH")
    );
    let view = f.set_currency(Cur::Eur);
    assert_eq!(view.euro_rate.as_deref(), Some("1\u{a0}$ = 0,8557\u{a0}€"));
    let i = command(&f.prepare().unwrap().request);
    assert_eq!(
        (i.ccy, i.eur, i.prices),
        (Ccy::Eur, Some(0.8557), Prices::WithTax)
    );

    let mut s = snap();
    s.rates.retain(|r| r.ccy != "EUR");
    s.projects[3].usd = 0.0;
    let f = drafts().invoice_form(ledger(s), FREE.into(), NOW).unwrap();
    for currency in [Cur::Eur, Cur::Uah] {
        let view = f.set_currency(currency);
        assert_eq!(view.currency, Cur::Usd);
        assert_eq!(
            view.currencies
                .iter()
                .filter(|c| c.unavailable.is_some())
                .count(),
            2
        );
    }
    // Клієнт у євро без курсу: долари.
    let mut s = snap();
    s.rates.clear();
    let f = drafts()
        .invoice_form(ledger(s), "p1797000000010".into(), NOW)
        .unwrap();
    assert_eq!(f.view().currency, Cur::Usd);
}

#[test]
fn shared_examples_give_the_same_invoice_totals() {
    let examples: Vec<Value> =
        serde_json::from_str(include_str!("../../../../tests/fixtures/estimate.json")).unwrap();
    for e in &examples {
        let name = e["name"].as_str().unwrap();
        let mut s = snap();
        for r in &mut s.rates {
            if let Some(k) = e["fx"][r.ccy.as_str()].as_f64() {
                r.k = k;
            }
        }
        let p = &mut s.projects[3];
        p.tax = e["tax"].as_f64().unwrap();
        p.usd = e["usd"].as_f64().unwrap();
        p.rows = e["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| Row {
                id: None,
                task: "x".into(),
                kind: "Other".into(),
                unit: if r["unit"] == "u" {
                    Unit::Units
                } else {
                    Unit::Days
                },
                rate: r["rate"].as_f64().unwrap(),
                days: r["days"].as_f64().unwrap(),
                ot: r["ot"].as_f64().unwrap(),
                ind: r["ind"].as_f64().unwrap(),
                note: None,
                masked: Vec::new(),
            })
            .collect();
        if p.rows.is_empty() {
            continue;
        }
        let f = drafts().invoice_form(ledger(s), FREE.into(), NOW).unwrap();
        for (key, currency, prices, code) in [
            ("usd_net", Cur::Usd, PriceKind::Net, "USD"),
            ("usd_tax", Cur::Usd, PriceKind::WithTax, "USD"),
            ("uah_net", Cur::Uah, PriceKind::Net, "UAH"),
            ("uah_tax", Cur::Uah, PriceKind::WithTax, "UAH"),
            ("eur_net", Cur::Eur, PriceKind::Net, "EUR"),
            ("eur_tax", Cur::Eur, PriceKind::WithTax, "EUR"),
        ] {
            let Some(want) = e["want"]["invoice"][key].as_f64() else {
                continue;
            };
            f.set_currency(currency);
            assert_eq!(
                total(&f.set_prices(prices)),
                money(want, code),
                "{name}: {key}"
            );
        }
    }
}

#[test]
fn an_unsaved_estimate_blocks_the_invoice() {
    let (d, l) = (drafts(), ledger(snap()));
    d.set_field(
        l.clone(),
        FREE.into(),
        EstimateField::Rate,
        "310".into(),
        NOW,
    )
    .unwrap();
    let f = d.clone().invoice_form(l, FREE.into(), NOW).unwrap();
    let view = f.view();
    assert!(view.blocked.unwrap().contains("незбережені") && !view.can_issue);
    assert!(f.prepare().is_err());
    d.discard(FREE.into());
    assert!(f.view().can_issue);
}

#[test]
fn a_repeated_issue_keeps_the_number_across_restarts() {
    let (d, l) = (drafts(), ledger(snap()));
    let f = d.clone().invoice_form(l.clone(), FREE.into(), NOW).unwrap();
    let first = f.prepare().unwrap();
    d.state().finish(&first.request, Reply::Unknown);
    let d = restarted(&d);
    let row = &d.unconfirmed(l.clone())[0];
    assert_eq!(row.title, "Рахунок № INV-2026-043");
    let detail = row.detail.as_ref().unwrap();
    assert_eq!(
        detail.text,
        format!("{} від 22.12.2026", dollars(1230.0).text)
    );
    assert!(!detail.hidden.contains("230"));
    // Форму відкрито заново: у ній відправлене, і правити його вже не можна.
    let f = d.clone().invoice_form(l.clone(), FREE.into(), NOW).unwrap();
    assert!(f.view().unknown.is_some() && f.view().pending.unwrap().handle == row.handle);
    f.set_text(F::No, "INV-2026-044".into());
    f.set_prices(PriceKind::WithTax);
    let view = f.view();
    assert_eq!(view.no.text, "INV-2026-043");
    assert_eq!(view.total.unwrap().text, dollars(1230.0).text);
    let again = f.prepare().unwrap();
    assert!(!again.repeats_earlier && again.note.is_none());
    assert_eq!(again.request.order, first.request.order);
    let retried = d.retry(d.unconfirmed(l.clone())[0].handle.clone()).unwrap();
    assert_eq!(retried.request.order, first.request.order);
    let sent = d.state().finish(
        &retried.request,
        Reply::Mac(Outcome::Done {
            receipt: Receipt {
                invoice: Some("INV-2026-043".into()),
                total: Some(1230.0),
                ..Receipt::default()
            },
            doc: Some(zeroize::Zeroizing::new(b"<html>".to_vec())),
        }),
    );
    assert_eq!(
        (sent.kind, sent.number.as_deref()),
        (SentKind::Done, Some("INV-2026-043"))
    );
    assert_eq!(sent.message.text, "Рахунок виставлено");
    // Сума старої команди, а не того, що стоїть у формі тепер.
    assert_eq!(sent.total.unwrap().text, dollars(1230.0).text);
    assert_eq!(sent.file.unwrap().name(), "INV-2026-043.pdf");
    assert!(d.unconfirmed(l.clone()).is_empty() && f.view().unknown.is_none());
}

#[test]
fn an_unknown_invoice_shows_what_was_sent() {
    let (d, l) = (drafts(), ledger(snap()));
    let f = d.clone().invoice_form(l.clone(), FREE.into(), NOW).unwrap();
    f.set_text(F::Cname, "Kava LLC".into());
    f.set_currency(InvoiceCurrency::Uah);
    let sent = f.prepare().unwrap();
    let total = f.view().total.unwrap().text;
    d.state().finish(&sent.request, Reply::Unknown);
    // Рахунок таки дійшов: у новому знімку його номер зайнятий, вільний — наступний, а
    // проєкт уже має неоплачений.
    let mut next = snap();
    next.next_invoice = Some("INV-2026-044".into());
    let mut inv = next.invoices[0].clone();
    inv.no = "INV-2026-043".into();
    next.invoices.push(inv);
    for p in &mut next.projects {
        if p.id.as_deref() == Some(FREE) {
            p.open = vec!["INV-2026-043".into()];
            p.rows[0].days *= 2.0;
        }
    }
    let l = ledger(next);
    let f = d.clone().invoice_form(l.clone(), FREE.into(), NOW).unwrap();
    f.set_text(F::Cname, "Інша".into());
    let view = f.view();
    assert_eq!(
        (view.no.text.as_str(), view.cname.text.as_str()),
        ("INV-2026-043", "Kava LLC")
    );
    assert!(view.no.error.is_none() && view.open_question.is_none() && view.can_issue);
    assert_eq!(view.total.unwrap().text, total);
    // «Не повторювати»: форма знову своя, і про неоплачений питає.
    d.forget(view.pending.unwrap().handle);
    let view = f.view();
    assert!(view.unknown.is_none() && view.open_question.is_some() && !view.can_issue);
    assert!(d.unconfirmed(l).is_empty());
}

#[test]
fn a_taken_number_is_replaced_in_the_form() {
    let (d, l) = (drafts(), ledger(snap()));
    let f = d.clone().invoice_form(l, FREE.into(), NOW).unwrap();
    let out = f.prepare().unwrap();
    let sent = d.state().finish(
        &out.request,
        Reply::Mac(Outcome::Refused(Refusal::NumberTaken(
            "INV-2026-050".into(),
        ))),
    );
    assert_eq!(sent.kind, SentKind::NumberTaken);
    assert_eq!(f.view().no.text, "INV-2026-050");
    let next = f.prepare().unwrap();
    assert_ne!(next.request.order.id, out.request.order.id);
}

#[test]
fn a_typed_form_survives_the_lock() {
    let l = ledger(snap());
    let phone = unlock(&block());
    let d = phone.drafts(Vec::new()).unwrap();
    let f = d.clone().invoice_form(l.clone(), KEY.into(), NOW).unwrap();
    f.view();
    // Нічого не набрано — і зберігати нічого.
    assert_eq!(d.sealed().unwrap(), Vec::<u8>::new());
    f.set_text(F::No, "INV-7".into());
    f.set_text(F::Date, "1.12.2026".into());
    f.set_text(F::Cname, "Нова назва".into());
    f.set_text(F::Agr, "Договір 5".into());
    f.set_profile("Валютний".into());
    f.set_currency(Cur::Usd);
    f.set_prices(PriceKind::WithTax);
    f.set_format(InvoiceFormat::En);
    f.set_replace(true);
    let back = phone.drafts(d.sealed().unwrap()).unwrap();
    let f = back
        .clone()
        .invoice_form(l.clone(), KEY.into(), NOW + 86_400)
        .unwrap();
    let view = f.view();
    assert_eq!(
        (view.no.text.as_str(), view.date.text.as_str()),
        ("INV-7", "1.12.2026")
    );
    assert_eq!(
        (view.cname.text.as_str(), view.agr.text.as_str()),
        ("Нова назва", "Договір 5")
    );
    assert_eq!(view.profile.as_deref(), Some("Валютний"));
    assert_eq!(
        (view.currency, view.prices, view.format, view.replace),
        (Cur::Usd, PriceKind::WithTax, InvoiceFormat::En, Some(true))
    );
    // Незмінене йде за даними Mac, а не з файла.
    assert_eq!(view.caddr.text, "м. Львів, вул. Вигадана, 7");

    // Дані змінилися, поки апка спала: це не помилка файла.
    let mut s = snap();
    s.profiles = vec!["Гривневий, основний".into()];
    s.rates.clear();
    s.projects[0].open = vec!["2026-040".into()];
    s.invoices[0].no = "INV-7".into();
    let f = back
        .clone()
        .invoice_form(ledger(s), KEY.into(), NOW)
        .unwrap();
    let view = f.view();
    assert_eq!(view.profile.as_deref(), Some("Гривневий, основний"));
    assert_eq!((view.replace, view.can_issue), (None, false));
    assert_eq!(view.no.error.as_deref(), Some("Цей номер уже зайнятий"));

    let view = f.reset();
    assert_eq!(view.no.text, "INV-2026-043");
    assert_eq!(back.sealed().unwrap(), Vec::<u8>::new());
}

#[test]
fn an_issued_invoice_or_a_removed_project_drops_the_form() {
    let (d, l) = (drafts(), ledger(snap()));
    let f = d.clone().invoice_form(l.clone(), FREE.into(), NOW).unwrap();
    f.set_text(F::Caddr, "адреса".into());
    let out = f.prepare().unwrap();
    d.state().finish(&out.request, Reply::Unknown);
    // Невідомо, чи дійшов: набране ще потрібне.
    assert_eq!(f.view().caddr.text, "адреса");
    d.state().finish(
        &out.request,
        Reply::Mac(Outcome::Done {
            receipt: Receipt::default(),
            doc: None,
        }),
    );
    assert_eq!(d.state().forms.len(), 0);
    assert_eq!(f.view().caddr.text, "");

    f.set_text(F::Caddr, "адреса".into());
    let mut s = snap();
    s.projects.remove(3);
    d.clone().invoice_form(ledger(s), KEY.into(), NOW).unwrap();
    assert_eq!(d.state().forms.len(), 0);
}

#[test]
fn a_masked_requisite_never_reaches_the_file() {
    let mut s = snap();
    s.clients[0].reg = "••••5678".into();
    s.clients[0].masked = vec!["reg".into()];
    let d = drafts();
    let f = d.clone().invoice_form(ledger(s), KEY.into(), NOW).unwrap();
    f.set_text(F::Creg, "1".into());
    f.set_text(F::Caddr, "інша".into());
    let state = d.state();
    assert_eq!(state.forms.len(), 1);
    assert_eq!(state.forms[0].creg, None);
    drop(state);
    let plain =
        phone_core::open_drafts(&Secret::from_bytes([2; 32]), &d.sealed().unwrap()).unwrap();
    let has = |needle: &str| plain.windows(needle.len()).any(|w| w == needle.as_bytes());
    assert!(has("інша") && !has("5678"));
}

#[test]
fn a_different_mac_total_is_told() {
    let (d, l) = (drafts(), ledger(snap()));
    let f = d.clone().invoice_form(l, FREE.into(), NOW).unwrap();
    let out = f.prepare().unwrap();
    let sent = d.state().finish(
        &out.request,
        Reply::Mac(Outcome::Done {
            receipt: Receipt {
                total: Some(1230.01),
                ..Receipt::default()
            },
            doc: None,
        }),
    );
    assert!(sent.message.text.contains(&dollars(1230.01).text));
    assert_eq!(sent.total.unwrap().text, dollars(1230.01).text);
}

#[test]
fn a_day_from_the_calendar_reads_like_the_default() {
    let f = form(FREE);
    assert_eq!(f.view().date_iso.as_deref(), Some("2026-12-22"));
    let view = f.set_text(F::Date, "2027-01-05".into());
    assert_eq!(
        (view.date.text.as_str(), view.date_iso.as_deref()),
        ("05.01.2027", Some("2027-01-05"))
    );
    // Неможливу дату не переписуємо: людині треба бачити, що саме не годиться.
    let view = f.set_text(F::Date, "31.02.2026".into());
    assert_eq!(
        (view.date.text.as_str(), view.date_iso),
        ("31.02.2026", None)
    );
    f.set_text(F::Date, "2027-01-05".into());
    assert_eq!(command(&f.prepare().unwrap().request).date, "2027-01-05");
}

#[test]
fn the_line_above_the_button_says_what_is_missing() {
    let f = form(KEY);
    assert!(f.view().blocked.unwrap().contains("окремий платіж"));
    assert_eq!(f.set_replace(true).blocked, None);
    assert!(f
        .set_text(F::No, String::new())
        .blocked
        .unwrap()
        .contains("помилками"));
}
