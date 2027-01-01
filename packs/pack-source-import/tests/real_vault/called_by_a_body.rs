use crate::fixtures::{documents_of, home, nested_call, request, signed, with_relay, zip_of};
use core_pack_api::decls::grant::{Holder, Reach};
use pack_source_import::forms::{
    Adapter, Attach, Counts, Format, Ran, SourceStated, UploadPut, Uploaded,
};
use pack_source_import::verbs;

#[test]
fn another_packs_body_calling_the_run_inside_an_owners_act_cannot_run_a_members_source_and_the_owners_own_call_can()
 {
    let mut v = with_relay();
    let member = v.let_in("member", Some(home()));
    v.give(
        Holder::person(member.person),
        None,
        &[verbs::UPLOAD_PUT, verbs::SOURCE_ATTACH],
        Reach::At(home()),
    );
    v.never_ask_for_reversible_work();
    let signer = Some(member.key);
    let attach = Attach {
        adapter: Adapter::Shipped(Format::TextFolder),
        standing: false,
    };
    let source: SourceStated = signed(&mut v, signer, verbs::SOURCE_ATTACH, &attach);
    let bytes = zip_of(&[("dunlin.txt", b"a dunlin on the mud")], &[]);
    let upload: Uploaded = signed(&mut v, signer, verbs::UPLOAD_PUT, &UploadPut { bytes });
    let args = request(source.source, Some(upload.upload), None);
    let nested = nested_call(&mut v, verbs::RUN, &args);
    assert_eq!(
        nested.refused.as_deref(),
        Some(core_grant::words::MISSING_POWER.as_str())
    );
    assert!(nested.done.is_none());
    let ran: Ran = v.owner(verbs::RUN, &args, home());
    assert_eq!(
        ran.counts,
        Counts {
            seen: 1,
            landed: 1,
            ..Counts::default()
        }
    );
    assert_eq!(documents_of(&mut v, ran.batch).len(), 1);
}
