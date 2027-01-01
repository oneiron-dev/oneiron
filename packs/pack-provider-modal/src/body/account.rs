//! The accounts: each is one workspace at Modal and the handle of the one token its control app takes.

use super::{Entry, answer, ask, unreadable};
use crate::forms::{AccountBindingRow, AccountSeen, BindArgs, Terms, UnbindArgs};
use crate::wire::{self, Meter, Version};
use crate::{PACK, kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::secret::Destination;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey};
use core_pack_api::{Answer, FarAnswer, LoginUse, RequestFrame};
use forms_compute::kit::{label, whole};
use forms_compute::names::words as said;
use forms_compute::rent::RequestCtx;
use forms_compute::{V1, encode};

/// The longest name of a workspace: it is a part of one label of an address.
const WORKSPACE_MAX: usize = 40;

pub fn account_id(workspace: &str) -> Id {
    Id::of(purposes::ACCOUNT, &[workspace.as_bytes()])
}

/// A name that is a whole part of one address: two dashes would end it.
fn is_a_workspace(name: &str) -> bool {
    whole::resource_id(name, WORKSPACE_MAX).is_some()
        && label::plain(name) == name
        && !name.contains("--")
}

fn binding(place: &Place, row: &AccountBindingRow) -> Id {
    Id::of(purposes::BINDING, &[&encode(place), &encode(row)])
}

/// The account a request is about, every part of the request's own context compared with its row.
pub(super) struct Bound {
    /// The workspace, whose address every request goes to. It is read from the row, and from no ask.
    pub workspace: String,
    pub terms: Terms,
    /// The tag on everything of this vault and account.
    pub tag: String,
    pub account: Id,
    login: Id,
}

impl Entry<'_> {
    /// One read under the account's token, at its own control app.
    pub(super) fn read(&self, bound: &Bound, request: RequestFrame) -> Result<FarAnswer, Refusal> {
        self.get(bound.with_login(request))
    }

    /// Who answers at the account's address. An app in another workspace answers and does nothing for this account.
    pub(super) fn app_of(&self, bound: &Bound) -> Result<Version, Refusal> {
        let far = self.read(bound, wire::version())?;
        let app = wire::version_seen(&far).ok_or_else(|| unreadable("the control app's word"))?;
        bound.is_of(&app.workspace)?;
        Ok(app)
    }

    /// One reading of the account's workspace, and the digest of its answer.
    pub(super) fn reading(&self, bound: &Bound, since: Moment) -> Result<(Meter, Id), Refusal> {
        let unread = || unreadable("the workspace's meter");
        let far = self.read(bound, wire::meter(since).ok_or_else(unread)?)?;
        let meter = wire::meter_seen(&far).ok_or_else(unread)?;
        bound.is_of(&meter.workspace)?;
        Ok((meter, wire::evidence(&far.body)))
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
        // One account is one workspace, and the port asks for no project in it: the three ids are one.
        let same = ctx.v == V1
            && ctx.provider == PACK
            && ctx.place == self.cx.place
            && ctx.workspace == ctx.account
            && ctx.project == ctx.account
            && ctx.binding_commit == binding(&row.place, &kept);
        if !same {
            let why = "the request names another pack, place, workspace or enrolment";
            return Err(Refusal::new(words::WRONG_ACCOUNT, why));
        }
        Ok(Bound {
            workspace: kept.workspace,
            terms: kept.terms,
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
        if !is_a_workspace(&asked.workspace) {
            return Err(unreadable("the workspace's name"));
        }
        let account = account_id(&asked.workspace);
        let row = AccountBindingRow {
            workspace: asked.workspace,
            login: asked.login,
            terms: asked.terms,
        };
        let key = RowKey::by_id(kinds::ACCOUNT, account);
        let before = self.view.get(&key);
        let expected = before.map_or(Expected::Absent, |row| Expected::Version(row.version()));
        let draft = Draft::in_form(key.clone(), kinds::ACCOUNT, self.cx.place, &row)
            .map_err(|_| unreadable("the account's row"))?;
        let batch = Batch::new().expect(key, expected).put(draft);
        answer(&seen(&self.cx.place, account, row), batch)
    }

    /// Lets an account go. One that a request still waits for an end of is kept: its box could not be deleted.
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
        if waits.any(|(_, _, row)| row.about.account() == asked.account && row.told.is_none()) {
            let why = "a request of the account has no end yet";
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
            Some(seen(&row.place, account_id(&kept.workspace), kept))
        };
        let all: Vec<AccountSeen> = here.filter_map(|(_, row)| read(row)).collect();
        answer(&all, Batch::new())
    }
}

impl Bound {
    fn is_of(&self, workspace: &str) -> Result<(), Refusal> {
        if workspace == self.workspace {
            return Ok(());
        }
        let why = "the control app answers for another workspace than the account's";
        Err(Refusal::new(words::WRONG_WORKSPACE, why))
    }

    /// The request at the address of this workspace's control app, under its own token.
    pub fn with_login(&self, mut request: RequestFrame) -> RequestFrame {
        request.host = wire::host(&self.workspace);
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
        host: wire::host(&row.workspace),
        workspace: row.workspace,
    }
}
