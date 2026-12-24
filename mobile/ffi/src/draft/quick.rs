//! Дії одним дотиком: відповідь на знахідку, мітка, повернення, «повернули»,
//! оновлення банку. Полів вони не мають, тож і чернетки їм не треба.

use std::sync::Arc;

use phone_core::{Change, DebtBack, FindAnswer, OpRefund, OpTag, Snapshot, Tag};

use super::outbox::Slot;
use super::{no_rights, refused, DraftError, Drafts, Outgoing};
use crate::ledger::edit::{
    allowed_tags, debt_by, deletable, editable, is_expense, is_income, lookup, rights, OpTagKind,
    GONE_OP,
};
use crate::ledger::Ledger;

/// Права на ці дії: дозвіл і Mac, що їх уміє.
pub(super) fn allowed(snap: &Snapshot) -> Result<&phone_core::Edit, DraftError> {
    if !snap.can_change {
        return Err(no_rights());
    }
    rights(snap).ok_or_else(|| refused("Спершу оновіть програму на Mac"))
}

#[uniffi::export]
impl Drafts {
    /// «Це підписка» чи «Ні» на знайдену.
    pub fn prepare_find(
        &self,
        ledger: Arc<Ledger>,
        key: String,
        mine: bool,
    ) -> Result<Outgoing, DraftError> {
        allowed(&ledger.snap)?;
        if !ledger.snap.finds.iter().any(|r| r.key == key) {
            return Err(refused("Такої підписки вже немає"));
        }
        let change = Change::SubscriptionFind(FindAnswer {
            key: key.clone(),
            mine,
        });
        self.checked(Slot::Regular(key), change)
    }

    /// Поставити чи зняти мітку. Хто винен — окремою формою.
    pub fn prepare_tag(
        &self,
        ledger: Arc<Ledger>,
        op: String,
        tag: Option<OpTagKind>,
    ) -> Result<Outgoing, DraftError> {
        let edit = allowed(&ledger.snap)?;
        let (_, found) = editable(&ledger.snap, &op).map_err(refused)?;
        let tag: Option<Tag> = tag.map(OpTagKind::wire);
        let fits = match tag {
            Some(tag) => allowed_tags(edit, found).iter().any(|(t, _)| *t == tag),
            None => is_expense(found),
        };
        if !fits {
            return Err(refused("Таку мітку цій операції не поставити"));
        }
        let change = Change::OpTag(OpTag {
            op: op.clone(),
            tag,
            who: None,
        });
        self.checked(Slot::Tag(op), change)
    }

    /// `of` — покупка, за яку повернули; `None` — її немає.
    pub fn prepare_refund(
        &self,
        ledger: Arc<Ledger>,
        op: String,
        refund: bool,
        of: Option<String>,
    ) -> Result<Outgoing, DraftError> {
        allowed(&ledger.snap)?;
        let (_, found) = editable(&ledger.snap, &op).map_err(refused)?;
        if !is_income(found) {
            return Err(refused("Повернення — лише надходження"));
        }
        let of = of.filter(|_| refund);
        if let Some(of) = &of {
            // Покупку не міняють, тож і стисла без подробиць годиться.
            let (_, bought) = lookup(&ledger.snap, of).ok_or_else(|| refused(GONE_OP))?;
            if !is_expense(bought) || bought.date > found.date {
                return Err(refused("Повернути можна лише витрату, що була раніше"));
            }
        }
        let change = Change::OpRefund(OpRefund {
            op: op.clone(),
            refund,
            of,
        });
        self.checked(Slot::Refund(op), change)
    }

    /// Видалити додану вручну. Підтвердження — `OpEdit::delete`.
    pub fn prepare_delete(&self, ledger: Arc<Ledger>, op: String) -> Result<Outgoing, DraftError> {
        let edit = allowed(&ledger.snap)?;
        let (_, found) = editable(&ledger.snap, &op).map_err(refused)?;
        if !deletable(edit, found) {
            return Err(refused("Цю операцію можна видалити лише на Mac"));
        }
        let name = Some(found.title.clone());
        let change = Change::OpDelete { op: op.clone() };
        self.outgoing_from(Slot::Delete(op), change, None, Vec::new(), None, name)
    }

    /// «Повернули» або знову винні.
    pub fn prepare_debt_back(
        &self,
        ledger: Arc<Ledger>,
        key: String,
        back: bool,
    ) -> Result<Outgoing, DraftError> {
        allowed(&ledger.snap)?;
        let (_, is_back) =
            debt_by(&ledger.snap, &key).ok_or_else(|| refused("Такого боргу вже немає"))?;
        if is_back == back {
            return Err(refused("Борг уже в цьому стані"));
        }
        let change = Change::DebtBack(DebtBack {
            key: key.clone(),
            back,
        });
        self.checked(Slot::Debt(key), change)
    }

    /// Оновити дані банку на Mac. Нічого не міняє, тож не запамʼятовується.
    pub fn prepare_bank(&self, ledger: Arc<Ledger>) -> Result<Outgoing, DraftError> {
        allowed(&ledger.snap)?;
        self.unkept(Change::BankSync {})
    }
}
