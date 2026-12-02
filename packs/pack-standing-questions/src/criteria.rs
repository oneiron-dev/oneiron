// PORTED FROM crates/oneiron/src/llm/decision/questions/criteria.rs @ fc850abbb26
//! A question's criteria, one form for every asker: every line a yes needs, any line that makes a no, and the lines
//! that are never a reason to say no. A changed line is a new definition, so the question's version versions the
//! triple. A task's "done means" uses the same form (each line the asker's own kind, hence the type parameter).

use serde::{Deserialize, Serialize};

/// The most bytes one line may hold (the old wire's `MAX_CRITERION_BYTES`).
pub const CRITERION_BYTES_AT_MOST: usize = 512;

/// The most lines the three lists hold together. A ceiling that keeps the process alive, set far above any author's
/// list: below it a list's length is no refusal (fix 9915).
pub const CRITERIA_LINES_AT_MOST: usize = 16_384;

/// The three lists of a question's criteria.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestionCriteria<Line = String> {
    #[serde(default = "Vec::<Line>::new")]
    pub yes_if_all: Vec<Line>,
    #[serde(default = "Vec::<Line>::new")]
    pub no_if_any: Vec<Line>,
    #[serde(default = "Vec::<Line>::new")]
    pub not_a_reason_to_say_no: Vec<Line>,
}

impl<Line> Default for QuestionCriteria<Line> {
    fn default() -> Self {
        Self { yes_if_all: Vec::new(), no_if_any: Vec::new(), not_a_reason_to_say_no: Vec::new() }
    }
}

/// How a rubric is worded for the question's answer type (fix 2181): a yes or no, a choice among options, a score,
/// or a place in the unit (a box or a point).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RubricWording {
    YesNo,
    Choice,
    Score,
    Location,
}

/// Why a triple is not a valid one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CriteriaRefused {
    /// A line that is empty or only white space.
    EmptyLine,
    /// A line over [`CRITERION_BYTES_AT_MOST`].
    LineTooLong,
    /// A line holding a NUL.
    LineHoldsNul,
    /// More than [`CRITERIA_LINES_AT_MOST`] lines in all.
    TooManyLines,
}

impl<Line> QuestionCriteria<Line> {
    /// No line in any of the three lists.
    pub fn is_empty(&self) -> bool {
        self.yes_if_all.is_empty() && self.no_if_any.is_empty() && self.not_a_reason_to_say_no.is_empty()
    }

    /// The same triple with each line mapped by `line`, in order.
    pub fn map_lines<Other>(&self, line: impl Fn(&Line) -> Other) -> QuestionCriteria<Other> {
        QuestionCriteria {
            yes_if_all: self.yes_if_all.iter().map(&line).collect(),
            no_if_any: self.no_if_any.iter().map(&line).collect(),
            not_a_reason_to_say_no: self.not_a_reason_to_say_no.iter().map(&line).collect(),
        }
    }

    /// Every line: the yes lines, then the no lines, then the lines that are never a reason to say no.
    pub fn lines(&self) -> impl Iterator<Item = &Line> {
        self.yes_if_all.iter().chain(&self.no_if_any).chain(&self.not_a_reason_to_say_no)
    }

    /// The count of lines in all three lists.
    pub fn line_count(&self) -> usize {
        self.yes_if_all.len() + self.no_if_any.len() + self.not_a_reason_to_say_no.len()
    }
}

impl QuestionCriteria {
    /// Each line nonempty, of at most [`CRITERION_BYTES_AT_MOST`] bytes, with no NUL; at most
    /// [`CRITERIA_LINES_AT_MOST`] lines in all.
    pub fn validate(&self) -> Result<(), CriteriaRefused> {
        if self.line_count() > CRITERIA_LINES_AT_MOST {
            return Err(CriteriaRefused::TooManyLines);
        }
        for line in self.lines() {
            if line.trim().is_empty() {
                return Err(CriteriaRefused::EmptyLine);
            }
            if line.len() > CRITERION_BYTES_AT_MOST {
                return Err(CriteriaRefused::LineTooLong);
            }
            if line.contains('\0') {
                return Err(CriteriaRefused::LineHoldsNul);
            }
        }
        Ok(())
    }

    /// What a yes means, for a rung that describes each answer: every line a yes needs holds and no line that
    /// makes a no does.
    pub fn yes_means(&self) -> String {
        self.describe("Every one of these holds: ", "None of these holds: ")
    }

    /// What a no means: a line a yes needs fails, or a line that makes a no holds.
    pub fn no_means(&self) -> String {
        self.describe("One of these fails: ", "One of these holds: ")
    }

    fn describe(&self, needs: &str, vetoes: &str) -> String {
        let mut parts = Vec::with_capacity(3);
        if !self.yes_if_all.is_empty() {
            parts.push(format!("{needs}{}.", self.yes_if_all.join("; ")));
        }
        if !self.no_if_any.is_empty() {
            parts.push(format!("{vetoes}{}.", self.no_if_any.join("; ")));
        }
        if !self.not_a_reason_to_say_no.is_empty() {
            parts.push(format!("Never a no on its own: {}.", self.not_a_reason_to_say_no.join("; ")));
        }
        parts.join(" ")
    }

    /// The triple as a rubric for a rung that reads prose, worded for a yes or no.
    pub fn rubric(&self) -> String {
        self.rubric_for(RubricWording::YesNo)
    }

    /// The triple as a rubric worded for `wording` (fix 2181), every line in order; a list with no line adds no
    /// heading.
    pub fn rubric_for(&self, wording: RubricWording) -> String {
        let [needs, vetoes, never] = match wording {
            RubricWording::YesNo => {
                ["Yes only if all of these hold:", "No if any of these holds:", "Not a reason to say no:"]
            }
            RubricWording::Choice => [
                "Choose an option only if all of these hold for it:",
                "Never choose an option for which any of these holds:",
                "Not a reason to pass over an option:",
            ],
            RubricWording::Score => [
                "Score high only if all of these hold:",
                "Score low if any of these holds:",
                "Not a reason to score lower:",
            ],
            RubricWording::Location => [
                "The target is only where all of these hold:",
                "It is not the target where any of these holds:",
                "Not a reason to call the target absent:",
            ],
        };
        let mut rubric = String::from("Criteria:");
        for (head, lines) in [(needs, &self.yes_if_all), (vetoes, &self.no_if_any), (never, &self.not_a_reason_to_say_no)]
        {
            if lines.is_empty() {
                continue;
            }
            rubric.push('\n');
            rubric.push_str(head);
            for line in lines {
                rubric.push_str("\n- ");
                rubric.push_str(line);
            }
        }
        rubric
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn triple(yes: &[&str], no: &[&str], never: &[&str]) -> QuestionCriteria {
        let own = |lines: &[&str]| lines.iter().map(|line| (*line).to_owned()).collect();
        QuestionCriteria { yes_if_all: own(yes), no_if_any: own(no), not_a_reason_to_say_no: own(never) }
    }

    #[test]
    fn fix_9915_a_long_list_is_no_refusal_below_the_ceiling() {
        let many: Vec<String> = (0..2_000).map(|at| format!("line {at}")).collect();
        let criteria =
            QuestionCriteria { yes_if_all: many.clone(), no_if_any: many.clone(), not_a_reason_to_say_no: many };
        assert_eq!(criteria.validate(), Ok(()));
        let over = QuestionCriteria {
            yes_if_all: vec!["x".to_owned(); CRITERIA_LINES_AT_MOST + 1],
            ..QuestionCriteria::default()
        };
        assert_eq!(over.validate(), Err(CriteriaRefused::TooManyLines));
    }

    #[test]
    fn a_line_empty_too_long_or_with_nul_is_refused() {
        assert_eq!(triple(&["  "], &[], &[]).validate(), Err(CriteriaRefused::EmptyLine));
        let long = "a".repeat(CRITERION_BYTES_AT_MOST + 1);
        assert_eq!(triple(&[], &[&long], &[]).validate(), Err(CriteriaRefused::LineTooLong));
        let at_most = "a".repeat(CRITERION_BYTES_AT_MOST);
        assert_eq!(triple(&[], &[&at_most], &[]).validate(), Ok(()));
        assert_eq!(triple(&[], &[], &["a\0b"]).validate(), Err(CriteriaRefused::LineHoldsNul));
    }

    #[test]
    fn yes_and_no_mean_the_triple_in_words() {
        let criteria = triple(&["paid", "signed"], &["void"], &["late"]);
        assert_eq!(
            criteria.yes_means(),
            "Every one of these holds: paid; signed. None of these holds: void. Never a no on its own: late."
        );
        assert_eq!(
            criteria.no_means(),
            "One of these fails: paid; signed. One of these holds: void. Never a no on its own: late."
        );
        assert_eq!(QuestionCriteria::<String>::default().yes_means(), "");
    }

    #[test]
    fn fix_2181_the_rubric_is_worded_for_the_answer_type() {
        let criteria = triple(&["red"], &[], &["small"]);
        assert_eq!(criteria.rubric(), "Criteria:\nYes only if all of these hold:\n- red\nNot a reason to say no:\n- small");
        assert!(criteria.rubric_for(RubricWording::Choice).contains("Choose an option only if all of these hold for it:"));
        assert!(criteria.rubric_for(RubricWording::Score).contains("Not a reason to score lower:"));
        assert!(criteria.rubric_for(RubricWording::Location).contains("The target is only where all of these hold:"));
        assert!(!criteria.rubric_for(RubricWording::Score).contains("Score low if any"));
    }

    proptest! {
        #[test]
        fn the_rubric_holds_every_line_in_order(
            yes in proptest::collection::vec("[a-z]{1,8}", 0..6),
            no in proptest::collection::vec("[a-z]{1,8}", 0..6),
            never in proptest::collection::vec("[a-z]{1,8}", 0..6),
        ) {
            let criteria = QuestionCriteria { yes_if_all: yes, no_if_any: no, not_a_reason_to_say_no: never };
            let rubric = criteria.rubric();
            let mut from = 0;
            for line in criteria.lines() {
                let needle = format!("\n- {line}");
                let at = rubric[from..].find(&needle).map(|at| at + from);
                prop_assert!(at.is_some());
                from = at.unwrap_or(from) + needle.len();
            }
            let mapped = criteria.map_lines(|line| line.len());
            prop_assert_eq!(mapped.line_count(), criteria.line_count());
        }
    }
}
