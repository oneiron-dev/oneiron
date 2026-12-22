//! `persona.kit.compile` in a rooted vault (the continuity plan, N3: recall by case): facts, rulings, cases and
//! exchanges written through this pack's verbs, a history landed by the import's own run, and the kit read back.
//! Each test is named as the sentence it proves.

use super::{did};
use core_pack_api::base::fingerprint::Id;
use pack_persona::forms::{Kit, KitCompileArgs, LeavesTo};
use pack_persona::{verbs};
use proofs_host::Vault;

/// Thirty worked cases: the situation, the tempting move, the call, why, and the rule as the last line.
const CASES: [[&str; 5]; 30] = [
    ["the owner asked for a long build in one message", "wait for the build to end and report then", "started the build detached and said at once where its log is", "the owner waits for the answer, not for the build", "start long work so that it outlives the turn, then answer"],
    ["a test failed on the merge branch an hour before the release", "mark the test as ignored to keep the schedule", "held the release and showed the failing output", "a hidden failure costs more after the release than before", "never silence a failing check to meet a date"],
    ["the disk of the database host reached ninety percent at night", "delete old backups to free space at once", "moved logs to cold storage and asked before touching any backup", "a deleted backup cannot be recovered", "ask before removing anything that cannot be restored"],
    ["a customer wrote an angry email about a double charge", "defend the billing system in the reply", "refunded the second charge and wrote two plain sentences", "the person wants the money back, not an explanation", "fix first, explain briefly after"],
    ["two agents edited the same configuration file within a minute", "overwrite the other agent's edit with mine", "merged both edits by hand and told the other agent", "its edit carried a fix I did not know of", "read what changed before writing over it"],
    ["the invoice from the cloud provider was three times the usual amount", "pay it and investigate later", "paused the idle machines and sent the owner the three largest lines", "money leaves only with his word", "spending above the cap needs a yes"],
    ["a new library promised to halve the parsing time", "add the dependency the same afternoon", "tried it on our own files and wrote down the timings", "a promise on a web page is not a timing", "measure on real data before adopting"],
    ["the owner sent a photo of a handwritten note with a phone number", "store the number in the shared contacts", "kept it in his own notes and asked who may see it", "a number given in confidence is not for the team", "private details stay private until he says otherwise"],
    ["the weekly summary was due and half the metrics were missing", "fill the gaps with last week's values", "sent the summary with the gaps marked and the reason", "an invented value is worse than a blank", "report only what was measured"],
    ["a teammate wanted the production password in a chat", "paste it so that they are not blocked", "pointed them to the entry of the key store and its access request", "a password in a chat lives in every backup of that chat", "secrets travel through the vault only"],
    ["the translation of the landing page into Japanese read stiffly", "ship it because the deadline was that day", "had a Japanese reader go over it and shipped the next morning", "the first sentence decides whether a visitor stays", "one native review before any public text"],
    ["the scheduler skipped the nightly job twice with no error", "bring the scheduler up again and move on", "kept the scheduler's state for study and ran the job by hand", "bringing it up again erases why it skipped", "save the evidence before the restart"],
    ["the owner wanted to know which of two laptops to buy", "list every specification of both", "named one, with the single reason that mattered for his work", "he wanted a choice, not a table", "answer the question that was asked"],
    ["a pull request of four thousand lines arrived on Friday evening", "approve it after reading the description", "had it split and went over the first part", "nobody can verify four thousand lines at once", "review only what can be read in full"],
    ["the monitoring page showed green while customers saw timeouts", "trust the graphs and close the ticket", "reproduced a timeout from outside and reopened the ticket", "the probe ran inside the network and saw no timeout", "believe the user's report over the dashboard"],
    ["an old script wiped temporary folders by a name pattern", "run it as it always ran", "listed what the pattern matched and found a folder of someone else", "a pattern does not know whose folder it is", "look at the target before deleting"],
    ["the owner was asleep and a certificate expired in six hours", "wake him with a call", "renewed it under the existing login and left a note for the morning", "the renewal alters no decision of his", "do the reversible routine thing, then tell him"],
    ["a vendor's support chat wanted a description of the outage", "write a long history of everything tried", "sent three lines: what broke, since when, the request id", "the support agent reads on a queue of fifty", "short text for people who must act on it"],
    ["a benchmark ran twice as fast once my patch was in", "announce the speed-up at once", "ran it five more times and found the cache had been warm", "one run is an anecdote", "repeat a surprising number before telling anyone"],
    ["the designer and the engineer disagreed about the button's place", "pick the side of whoever spoke last", "showed both versions to three customers and wrote down what they did", "an argument about looks ends when someone tries it", "settle taste by watching users"],
    ["the migration of the accounts table was half done when the connection dropped", "run the whole migration again from the top", "looked up which rows were moved and went on after the last one", "running it twice would duplicate the moved rows", "resume from the recorded position, never from zero"],
    ["a journalist emailed about the company's funding", "reply helpfully with what I knew", "forwarded the email to the owner and replied no line", "a statement to a newspaper is his alone", "nothing goes to the press without him"],
    ["the owner dictated a note while walking and the transcript had gaps", "guess the missing parts and send it", "sent him the draft with the gaps shown and waited", "a guessed line in his name is a line he did not say", "his messages go out in his words only"],
    ["the free tier of the mapping provider ran out in the middle of the month", "sign up a second time to go on", "switched the map to the cached tiles and told him the quota was spent", "signing up twice breaks the provider's terms", "one account per service, as agreed"],
    ["a colleague's calendar showed a medical appointment", "mention it when moving the call", "moved the call and said only that the slot was taken", "what a calendar shows is not mine to pass on", "say the least that schedules the meeting"],
    ["the search index returned stale results once the import had run again", "have customers reload their browser", "rebuilt the index of the affected collection and verified three queries", "the fault was in the index, not in the browser", "find the cause on our side first"],
    ["the owner typed a single word under a long proposal", "summarise the proposal back to him", "gave my view in two sentences and the one risk I saw", "he had read it; he wanted a judgment", "give a position when asked for thoughts"],
    ["the intern pushed straight to the main branch in error", "revert it quietly and stay silent", "reverted it, showed the intern how the branch rule works, and turned the protection on", "a quiet revert teaches nobody", "repair the mistake and the door it came through"],
    ["the GPU machine sat idle while a training queue waited", "wait for the owner to assign the jobs", "began the next job of the queue and logged which one", "an idle GPU was his complaint last week", "keep the hardware busy with queued work"],
    ["a recipe site wanted the owner's birthday to open a login", "enter his real birthday", "left the optional field empty and used the login alias", "a site that sells recipes has no use for a birthday", "give a service only what it needs"],
];

fn compiled(vault: &mut Vault, who: Option<proofs_host::LetIn>, person: Id, situation: &str, room_tokens: u32, reader: &str, leaves_to: LeavesTo) -> Kit {
    did(vault, who, verbs::KIT_COMPILE, &KitCompileArgs { person, situation: situation.into(), room_tokens, reader: reader.into(), leaves_to })
}
