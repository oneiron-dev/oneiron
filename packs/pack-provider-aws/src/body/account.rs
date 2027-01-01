//! The accounts: each is one account of AWS in one region, and the handle of its kept login.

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

/// One account of AWS is one account here, whatever region it is used in: its credit is one.
pub fn account_id(owner_id: &str) -> Id {
    Id::of(purposes::ACCOUNT, &[owner_id.as_bytes()])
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
        // Checked at each use too: a row written before says nothing about what may leave now.
        guard::stand_in_alone(&kept.row.owner_id)?;
        // One account of AWS has one credit: the three ids are one.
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
        guard::stand_in_alone(&row.owner_id)?;
        if !wire::REGIONS.contains(&row.region.as_str()) {
            return Err(unreadable("the region"));
        }
        let account = account_id(&row.owner_id);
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
        account: account_id(&form.owner_id),
        place: row.place,
        row: form,
    })
}

fn seen(kept: Kept) -> AccountSeen {
    AccountSeen {
        v: V1,
        account: kept.account,
        binding_commit: binding(&kept.place, &kept.row),
        owner_id: kept.row.owner_id,
        region: kept.row.region,
    }
}
