//! The accounts: each is one workspace at Modal and the handle of the one token its control app takes.

use super::*;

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
    /// Whether the app at the account's address is the one this pack carries. An app in another workspace answers and
    /// does nothing for this account.
    pub(super) fn is_ours(&self, bound: &Bound) -> Result<bool, Refusal> {
        let far = self.read(bound, wire::request("GET", "/v1/version"))?;
        let seen = wire::version_seen(&far).ok_or_else(|| unreadable("the control app's word"))?;
        bound.is_of(&seen.0)?;
        Ok(seen.1)
    }

    /// One reading of the account's workspace, and the digest of its answer.
    pub(super) fn reading(&self, bound: &Bound, since: Moment) -> Result<(Meter, Id), Refusal> {
        let unread = || unreadable("the workspace's meter");
        let far = self.read(bound, wire::meter(since).ok_or_else(unread)?)?;
        let meter = wire::meter_seen(&far).ok_or_else(unread)?;
        bound.is_of(&meter.workspace)?;
        Ok((meter, wire::evidence(&far.body)))
    }

    fn account(&self, account: Id, at: impl Fn(&Place) -> bool) -> Result<Row, Refusal> {
        let row = self.view.get(&RowKey::by_id(kinds::ACCOUNT, account));
        let row = row.filter(|row| row.kind == kinds::ACCOUNT && at(&row.place));
        row.ok_or_else(|| Refusal::new(words::NO_SUCH_ACCOUNT, "the account is not bound"))
    }

    pub(super) fn bound(&self, ctx: &RequestCtx) -> Result<Bound, Refusal> {
        let row = self.account(ctx.account, |place| self.cx.place.is_inside(place))?;
        let kept = row.read_in_form::<AccountBindingRow>();
        let kept = kept.map_err(|_| unreadable("the account's row"))?;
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
        let was = self.view.get(&key).map(|row| row.version());
        let was = was.map_or(Expected::Absent, Expected::Version);
        let draft = Draft::in_form(key.clone(), kinds::ACCOUNT, self.cx.place, &row);
        let draft = draft.map_err(|_| unreadable("the account's row"))?;
        let batch = Batch::new().expect(key, was).put(draft);
        answer(&seen(&self.cx.place, account, row), batch)
    }

    /// Lets an account go, once nothing of it can need its token: each create is known to have made nothing or its box
    /// is over, and each request has its end.
    pub(super) fn unbind(&self, args: &[u8]) -> Result<Answer, Refusal> {
        self.by_the_owner()?;
        let asked: UnbindArgs = ask(args)?;
        let key = RowKey::by_id(kinds::ACCOUNT, asked.account);
        let row = self.account(asked.account, |place| *place == self.cx.place)?;
        let was = Expected::Version(row.version());
        let open = |row: &RequestRow| row.is_open(self.cx.at);
        if (self.requests()).any(|(_, _, row)| row.about.account() == asked.account && open(&row)) {
            let why = "a box of the account may stand, or a request has no end yet";
            return Err(Refusal::new(said::IN_DOUBT, why));
        }
        answer(&(), Batch::new().expect(key.clone(), was).delete(key))
    }

    pub(super) fn accounts(&self) -> Result<Answer, Refusal> {
        let rows = self.view.scan(&kinds::ACCOUNT, b"").into_iter();
        let seen = |(_, row): (_, Row)| {
            let ours = row.kind == kinds::ACCOUNT && row.place.is_inside(&self.cx.place);
            let kept = row.read_in_form::<AccountBindingRow>().ok()?;
            ours.then(|| seen(&row.place, account_id(&kept.workspace), kept))
        };
        say(&rows.filter_map(seen).collect::<Vec<AccountSeen>>())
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
