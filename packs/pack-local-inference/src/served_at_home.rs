// REWRITE (brief section 6, sentence 8: "a call served at home reaches no verb that declares money")
//! THE NO-PAYMENT LINE. A call served on this machine costs nothing and pays nobody: the answer carries the model's
//! parts and its usage as the organ counted it, names no other model (`model_answered` is None: the request's model
//! is the one that answered), and is whole (`partial` None unless a part failed). The declaration holds the rest,
//! proved in the tests below: no verb of the pack declares money, the serve entry calls no port (the fetch calls
//! the one read outside, a GET), no request row is of the class Pay, no effect is guarded.

use crate::forms::slot::{Failure, Finish, Part, SlotAnswer, Terminal, Usage};

/// The answer of a call served here.
pub fn served(parts: Vec<Part>, finish: Finish, usage: Option<Usage>, partial: Option<Failure>) -> SlotAnswer {
    SlotAnswer::Served { parts, terminal: Terminal { finish, usage, model_answered: None, partial } }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::declaration;
    use core_pack_api::decls::secret::RequestClass;

    #[test]
    fn money_leaving_no_verb_of_the_pack_declares_money_and_the_serve_entry_calls_no_port() {
        let d = declaration();
        assert!(!d.verbs.is_empty());
        for verb in &d.verbs {
            assert!(verb.money.is_none(), "{} declares money", verb.name);
            // The serve and describe entries call no port at all; the fetch (a pinned file) and the want (the model
            // card) call only the source's read.
            let allowed: &[&str] = if [crate::jobs::FETCH, crate::verbs::WANT].contains(&verb.name) { &["local.source.file"] } else { &[] };
            assert!(verb.ports.iter().all(|call| allowed.contains(&call.operation.as_str())), "{} calls a port", verb.name);
        }
        let reaches: Vec<_> = d.ports_offered.iter().flat_map(|port| port.operations.iter().map(|op| op.reach)).collect();
        assert_eq!(reaches, vec![core_pack_api::Reach::ReadOutside]);
        assert!(d.effects.iter().all(|effect| !effect.guarded));
        assert!(d.requests.shapes.iter().all(|shape| shape.class != RequestClass::Pay && shape.method == "GET"));
    }

    #[test]
    fn a_served_answer_names_no_other_model_and_is_whole() {
        let SlotAnswer::Served { terminal, .. } = served(vec![Part::Vector { values: vec![0.5] }], Finish::Stop, None, None) else { panic!() };
        assert_eq!(terminal.model_answered, None);
        assert_eq!(terminal.partial, None);
    }
}
