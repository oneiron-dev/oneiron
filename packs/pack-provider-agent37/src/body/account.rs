//! The accounts: each is one workspace, and the handles of its two kept keys.

use super::{Entry, answer, ask, say, unreadable};
use crate::forms::{AccountRow, AccountSeen, ConnectArgs};
use crate::{PACK, kinds, purposes, wire, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::secret::Destination;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::{Answer, LoginUse, RequestFrame};
use forms_compute::kit::label;
use forms_compute::rent::RequestCtx;
use forms_compute::{V1, encode};

/// One workspace has one wallet: it is one account, whatever keys it is reached by.
pub fn account_id(workspace: &str) -> Id {
    Id::of(purposes::ACCOUNT, &[workspace.as_bytes()])
}

fn binding(place: &Place, row: &AccountRow) -> Id {
    Id::of(purposes::BINDING, &[&encode(place), &encode(row)])
}

/// An account that stands here.
pub struct Kept {
    pub account: Id,
    pub place: Place,
    pub row: AccountRow,
}

impl Kept {
    /// The request under the key the account holds for the request's own host, and for no other.
    pub fn with_login(&self, mut request: RequestFrame) -> RequestFrame {
        let login = match request.host.as_str() {
            wire::SANDBOX => self.row.sandbox_login,
            _ => self.row.billing_login,
        };
        request.login = Some(LoginUse {
            login,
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
        // One account is one workspace with one wallet: the three ids are one.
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
        let fits = |b: u8| b.is_ascii_graphic();
        if !(1..=128).contains(&row.workspace.len()) || !row.workspace.bytes().all(fits) {
            return Err(unreadable("the workspace"));
        }
        // Each key is kept for one host and placed in its own way: one handle cannot be both.
        if row.billing_login == row.sandbox_login {
            return Err(unreadable("the two logins"));
        }
        let account = account_id(&row.workspace);
        let key = RowKey::by_id(kinds::ACCOUNT, account);
        let before = self.view.get(&key);
        let batch = self.write(key, before.as_ref(), &row)?;
        let place = self.cx.place;
        let kept = Kept {
            account,
            place,
            row,
        };
        answer(&seen(kept), batch)
    }

    pub(super) fn accounts(&self) -> Result<Answer, Refusal> {
        let rows = self.view.scan(&kinds::ACCOUNT, b"").into_iter();
        let all = rows.filter_map(|(_, row)| read(&row));
        let here = all.filter(|kept| kept.place.is_inside(&self.cx.place));
        let all: Vec<AccountSeen> = here.map(seen).collect();
        say(&all)
    }

    pub(super) fn account(&self, account: &Id) -> Option<Kept> {
        read(&self.view.get(&RowKey::by_id(kinds::ACCOUNT, *account))?)
    }
}

fn read(row: &Row) -> Option<Kept> {
    let form = row.read_in_form::<AccountRow>().ok()?;
    (row.kind == kinds::ACCOUNT).then(|| Kept {
        account: account_id(&form.workspace),
        place: row.place,
        row: form,
    })
}

fn seen(kept: Kept) -> AccountSeen {
    AccountSeen {
        v: V1,
        account: kept.account,
        binding_commit: binding(&kept.place, &kept.row),
        workspace: kept.row.workspace,
    }
}
