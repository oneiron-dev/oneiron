//! The accounts: each is one project on one billing account, and the handle of its kept login.

use super::{Entry, answer, ask, say, unreadable};
use crate::forms::{AccountRow, AccountSeen, ConnectArgs};
use crate::{PACK, guard, kinds, purposes, wire, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::secret::Destination;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::{Answer, LoginUse, RequestFrame};
use forms_compute::kit::label;
use forms_compute::rent::RequestCtx;
use forms_compute::{V1, encode};

/// Another billing account is another credit, so it is another account here, for the same project too.
pub fn account_id(project: &str, billing_account: &str) -> Id {
    let parts = [project.as_bytes(), billing_account.as_bytes()];
    Id::of(purposes::ACCOUNT, &parts)
}

fn binding(place: &Place, row: &AccountRow) -> Id {
    Id::of(purposes::BINDING, &[&encode(place), &encode(row)])
}

/// An account that stands here.
pub(super) struct Kept {
    pub account: Id,
    pub place: Place,
    pub row: AccountRow,
}

impl Kept {
    /// The request under the account's login, which is for the request's own host.
    pub fn with_login(&self, mut request: RequestFrame) -> RequestFrame {
        request.login = Some(LoginUse {
            login: self.row.login,
            account: self.account,
            destination: Destination {
                host: request.host.clone(),
                subdomains: false,
            },
        });
        request
    }
}

impl Entry<'_> {
    /// The account a request is about, every part of the request's own context compared with its row, and the tag on
    /// everything of this vault and account.
    pub(super) fn bound(&self, ctx: &RequestCtx) -> Result<(Kept, String), Refusal> {
        let no_account = || Refusal::new(words::NO_SUCH_ACCOUNT, "the account is not connected");
        let kept = self.account(&ctx.account);
        let kept = kept.filter(|kept| self.cx.place.is_inside(&kept.place));
        let kept = kept.ok_or_else(no_account)?;
        // One account is one project on one billing account: the three ids are one.
        let same = ctx.v == V1
            && ctx.provider == PACK
            && ctx.place == self.cx.place
            && ctx.account == kept.account
            && ctx.workspace == ctx.account
            && ctx.project == ctx.account
            && ctx.binding_commit == binding(&kept.place, &kept.row);
        if !same {
            let why = "the request names another pack, place, project or enrolment of the account";
            return Err(Refusal::new(words::WRONG_ACCOUNT, why));
        }
        Ok((kept, label::vault_tag(&ctx.scope, &ctx.account)))
    }

    pub(super) fn connect(&self, args: &[u8]) -> Result<Answer, Refusal> {
        let ConnectArgs { row, .. } = ask(args)?;
        let number = row.billing_account.strip_prefix("billingAccounts/");
        let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
        let fits = |number: &str| (1..=64).contains(&number.len()) && number.bytes().all(plain);
        if !wire::plain(&row.project) || !number.is_some_and(fits) {
            return Err(unreadable("the project or its billing account"));
        }
        if !guard::policy::ALL.contains(&row.sku_policy) {
            return Err(unreadable("what the credit pays for"));
        }
        let account = account_id(&row.project, &row.billing_account);
        let place = self.cx.place;
        let kept = Kept {
            account,
            place,
            row,
        };
        if self.billing(&kept)?.0 != kept.row.billing_account {
            let why = "Google names another billing account for the project";
            return Err(Refusal::new(words::WRONG_ACCOUNT, why));
        }
        let key = RowKey::by_id(kinds::ACCOUNT, account);
        let before = self.view.get(&key);
        let batch = self.write(key, before.as_ref(), &kept.row)?;
        answer(&seen(kept), batch)
    }

    pub(super) fn accounts(&self) -> Result<Answer, Refusal> {
        let here = |kept: &Kept| kept.place.is_inside(&self.cx.place);
        let all = self.every_account().into_iter().filter(here).map(seen);
        let all: Vec<AccountSeen> = all.collect();
        say(&all)
    }

    /// Every account the act may see, wherever it stands: the pack's own job runs in no account's place.
    pub(super) fn every_account(&self) -> Vec<Kept> {
        let rows = self.view.scan(&kinds::ACCOUNT, b"").into_iter();
        rows.filter_map(|(_, row)| read(&row)).collect()
    }

    pub(super) fn account(&self, account: &Id) -> Option<Kept> {
        read(&self.view.get(&RowKey::by_id(kinds::ACCOUNT, *account))?)
    }
}

fn read(row: &Row) -> Option<Kept> {
    let form = row.read_in_form::<AccountRow>().ok()?;
    (row.kind == kinds::ACCOUNT).then(|| Kept {
        account: account_id(&form.project, &form.billing_account),
        place: row.place,
        row: form,
    })
}

fn seen(kept: Kept) -> AccountSeen {
    AccountSeen {
        v: V1,
        account: kept.account,
        binding_commit: binding(&kept.place, &kept.row),
        project: kept.row.project,
        billing_account: kept.row.billing_account,
        sku_policy: kept.row.sku_policy,
    }
}
