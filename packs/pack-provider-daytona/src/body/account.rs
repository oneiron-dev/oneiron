//! The accounts: each is one organization at Daytona and the handle of the one key that reads it.

use super::{Entry, answer, ask, unreadable};
use crate::forms::{AccountBindingRow, AccountSeen, BindArgs, UnbindArgs};
use crate::wire::{self, Key};
use crate::{PACK, kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::secret::Destination;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey};
use core_pack_api::{Answer, FarAnswer, LoginUse, RequestFrame};
use forms_compute::kit::{label, whole};
use forms_compute::names::words as said;
use forms_compute::rent::RequestCtx;
use forms_compute::{V1, encode};

/// The longest id of an organization.
const ORGANIZATION_MAX: usize = 64;

pub fn account_id(organization: &str) -> Id {
    Id::of(purposes::ACCOUNT, &[organization.as_bytes()])
}

fn binding(place: &Place, row: &AccountBindingRow) -> Id {
    Id::of(purposes::BINDING, &[&encode(place), &encode(row)])
}

/// The account a request is about, every part of the request's own context compared with its row.
pub(super) struct Bound {
    /// The organization every path names. It is read from the row, and from no ask.
    pub organization: String,
    /// The tag on everything of this vault and account.
    pub tag: String,
    pub account: Id,
    login: Id,
}

impl Entry<'_> {
    /// One read under the account's key, at the host the request names.
    pub(super) fn read(&self, bound: &Bound, request: RequestFrame) -> Result<FarAnswer, Refusal> {
        self.get(bound.with_login(request))
    }

    /// The key as Daytona knows it. A key of another organization reads and makes nothing for this account.
    pub(super) fn key_of(&self, bound: &Bound) -> Result<Key, Refusal> {
        let far = self.read(bound, wire::key())?;
        let key = wire::key_seen(&far).ok_or_else(|| unreadable("Daytona's word on the key"))?;
        if key.organization == bound.organization {
            return Ok(key);
        }
        let why = "the key is of another organization than the account";
        Err(Refusal::new(words::WRONG_ORGANIZATION, why))
    }

    pub(super) fn bound(&self, ctx: &RequestCtx) -> Result<Bound, Refusal> {
        let no_account = || Refusal::new(words::NO_SUCH_ACCOUNT, "the account is not bound");
        let row = self
            .view
            .get(&RowKey::by_id(kinds::ACCOUNT, ctx.account))
            .filter(|row| row.kind == kinds::ACCOUNT && self.cx.place.is_inside(&row.place))
            .ok_or_else(no_account)?;
        let kept = row
            .read_in_form::<AccountBindingRow>()
            .map_err(|_| unreadable("the account's row"))?;
        // One account is one organization, and the port asks for no project in it: the three ids are one.
        let same = ctx.v == V1
            && ctx.provider == PACK
            && ctx.place == self.cx.place
            && ctx.workspace == ctx.account
            && ctx.project == ctx.account
            && ctx.binding_commit == binding(&row.place, &kept);
        if !same {
            let why = "the request names another pack, place, organization or enrolment";
            return Err(Refusal::new(words::WRONG_ACCOUNT, why));
        }
        Ok(Bound {
            organization: kept.organization,
            tag: label::vault_tag(&ctx.scope, &ctx.account),
            account: ctx.account,
            login: kept.login,
        })
    }

    /// Whose keys the vault uses is the Owner's alone to say, and no other pack says it for them.
    fn by_the_owner(&self) -> Result<(), Refusal> {
        let owners = self.core.owners()?;
        if self.cx.actor_is_owner(&owners) && !self.core.called_by_a_body() {
            return Ok(());
        }
        let why = "an account is bound and let go by the Owner";
        Err(Refusal::new(said::NOT_OWNER, why))
    }

    pub(super) fn bind(&self, args: &[u8]) -> Result<Answer, Refusal> {
        self.by_the_owner()?;
        let asked: BindArgs = ask(args)?;
        whole::resource_id(&asked.organization, ORGANIZATION_MAX)
            .ok_or_else(|| unreadable("the organization's id"))?;
        let account = account_id(&asked.organization);
        let row = AccountBindingRow {
            organization: asked.organization,
            login: asked.login,
        };
        let key = RowKey::by_id(kinds::ACCOUNT, account);
        let before = self.view.get(&key);
        let expected = before.map_or(Expected::Absent, |row| Expected::Version(row.version()));
        let draft = Draft::in_form(key.clone(), kinds::ACCOUNT, self.cx.place, &row)
            .map_err(|_| unreadable("the account's row"))?;
        let batch = Batch::new().expect(key, expected).put(draft);
        answer(&seen(&self.cx.place, account, row), batch)
    }

    /// Lets an account go. One that a box may still stand under, or that a request has no word for yet, is kept: its key
    /// is the only one that can delete that box. Another key is bound over it, and nothing new is made when the
    /// scheduler's own row of the account says so.
    pub(super) fn unbind(&self, args: &[u8]) -> Result<Answer, Refusal> {
        self.by_the_owner()?;
        let asked: UnbindArgs = ask(args)?;
        let key = RowKey::by_id(kinds::ACCOUNT, asked.account);
        let row = self
            .view
            .get(&key)
            .filter(|row| row.kind == kinds::ACCOUNT && row.place == self.cx.place)
            .ok_or_else(|| Refusal::new(words::NO_SUCH_ACCOUNT, "the account is not bound"))?;
        let mut waits = self.requests().into_iter();
        if waits.any(|(_, _, row)| row.about.account() == asked.account && row.is_open()) {
            let why = "a box of the account is not proved gone, or a request has no end yet";
            return Err(Refusal::new(said::IN_DOUBT, why));
        }
        let expected = Expected::Version(row.version());
        answer(&(), Batch::new().expect(key.clone(), expected).delete(key))
    }

    pub(super) fn accounts(&self) -> Result<Answer, Refusal> {
        let rows = self.view.scan(&kinds::ACCOUNT, b"").into_iter();
        let here = rows
            .filter(|(_, row)| row.kind == kinds::ACCOUNT && row.place.is_inside(&self.cx.place));
        let read = |row: Row| {
            let kept = row.read_in_form::<AccountBindingRow>().ok()?;
            Some(seen(&row.place, account_id(&kept.organization), kept))
        };
        let all: Vec<AccountSeen> = here.filter_map(|(_, row)| read(row)).collect();
        answer(&all, Batch::new())
    }
}

impl Bound {
    pub fn with_login(&self, mut request: RequestFrame) -> RequestFrame {
        request.login = Some(LoginUse {
            login: self.login,
            account: self.account,
            destination: Destination {
                host: request.host.clone(),
                subdomains: false,
            },
        });
        request
    }
}

fn seen(place: &Place, account: Id, row: AccountBindingRow) -> AccountSeen {
    AccountSeen {
        v: V1,
        account,
        binding_commit: binding(place, &row),
        organization: row.organization,
    }
}
