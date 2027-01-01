//! The accounts: each is one workspace at the service and the handle of its kept key.

use super::{Entry, answer, ask, unreadable};
use crate::forms::{AccountRow, AccountSeen, ConnectArgs};
use crate::{PACK, kinds, purposes, wire, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey};
use core_pack_api::{Answer, LoginUse, RequestFrame};
use forms_compute::kit::{label, whole};
use forms_compute::rent::RequestCtx;
use forms_compute::{V1, encode};

/// The longest name of a workspace.
const WORKSPACE_MAX: usize = 64;

pub fn account_id(workspace: &str) -> Id {
    Id::of(purposes::ACCOUNT, &[workspace.as_bytes()])
}

fn binding(place: &Place, row: &AccountRow) -> Id {
    Id::of(purposes::BINDING, &[&encode(place), &encode(row)])
}

/// The account a request is about, every part of the request's own context compared with its row.
pub(super) struct Bound {
    pub account: Id,
    /// The tag on everything of this vault and account.
    pub tag: String,
    login: LoginUse,
}

impl Bound {
    pub fn with_login(&self, mut request: RequestFrame) -> RequestFrame {
        request.login = Some(self.login.clone());
        request
    }
}

impl Entry<'_> {
    pub(super) fn bound(&self, ctx: &RequestCtx) -> Result<Bound, Refusal> {
        let no_account = || Refusal::new(words::NO_SUCH_ACCOUNT, "the account is not connected");
        let row = self
            .view
            .get(&RowKey::by_id(kinds::ACCOUNT, ctx.account))
            .filter(|row| row.kind == kinds::ACCOUNT && self.cx.place.is_inside(&row.place))
            .ok_or_else(no_account)?;
        let kept = row
            .read_in_form::<AccountRow>()
            .map_err(|_| unreadable("the account's row"))?;
        // One account is one workspace here, which has no projects: the three ids are one.
        let same = ctx.v == V1
            && ctx.provider == PACK
            && ctx.place == self.cx.place
            && ctx.workspace == ctx.account
            && ctx.project == ctx.account
            && ctx.binding_commit == binding(&row.place, &kept);
        if !same {
            let why =
                "the request names another pack, place, workspace or enrolment of the account";
            return Err(Refusal::new(words::WRONG_ACCOUNT, why));
        }
        Ok(Bound {
            account: ctx.account,
            tag: label::vault_tag(&ctx.scope, &ctx.account),
            login: LoginUse {
                login: kept.login,
                account: ctx.account,
                destination: wire::destination(),
            },
        })
    }

    pub(super) fn connect(&self, args: &[u8]) -> Result<Answer, Refusal> {
        let asked: ConnectArgs = ask(args)?;
        whole::resource_id(&asked.workspace, WORKSPACE_MAX)
            .ok_or_else(|| unreadable("the workspace's name"))?;
        let account = account_id(&asked.workspace);
        let row = AccountRow {
            workspace: asked.workspace,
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

    pub(super) fn accounts(&self) -> Result<Answer, Refusal> {
        let rows = self.view.scan(&kinds::ACCOUNT, b"").into_iter();
        let here = rows
            .filter(|(_, row)| row.kind == kinds::ACCOUNT && row.place.is_inside(&self.cx.place));
        let read = |row: core_pack_api::rows::store::Row| {
            let kept = row.read_in_form::<AccountRow>().ok()?;
            Some(seen(&row.place, account_id(&kept.workspace), kept))
        };
        let all: Vec<AccountSeen> = here.filter_map(|(_, row)| read(row)).collect();
        answer(&all, Batch::new())
    }
}

fn seen(place: &Place, account: Id, row: AccountRow) -> AccountSeen {
    AccountSeen {
        v: V1,
        account,
        binding_commit: binding(place, &row),
        workspace: row.workspace,
    }
}
