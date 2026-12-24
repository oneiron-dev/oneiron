//! What a program of a plan is shown beside the rows, where its step names it (`crate::plan::ShownMore`): the vectors the
//! vault keeps of them, how alike they are, how they are linked. Each stands in the program's input under its name, after
//! all that a program is told as ever ([`ProgramAsked`]); what a step does not name is not there at all.
//!
//! A row is told of by its number `n` in that input and by nothing else, and only a row the program is shown has one.

use crate::plan::ProgramAsked;
use core_pack_api::base::Id;
use serde::Serialize;

/// A vector, and the space it is said to lie in: the vault says it of each it keeps or makes, and whoever hands in the
/// question's may leave it out.
pub type InSpace = (Vec<f32>, Option<Id>);

/// The input of a program whose step names something.
#[derive(Debug, Serialize)]
pub struct AskedAndMore<'a> {
    #[serde(flatten)]
    pub asked: &'a ProgramAsked,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vectors: Option<Vectors<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub similarities: Option<Similarities>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub links: Option<Vec<Links>>,
}

/// The vectors themselves, each number as it is kept.
#[derive(Debug, Serialize)]
pub struct Vectors<'a> {
    /// `None`: the ask has no vector.
    pub question: Option<QuestionVector<'a>>,
    pub rows: Vec<RowVector<'a>>,
}

#[derive(Debug, Serialize)]
pub struct QuestionVector<'a> {
    pub vector: &'a [f32],
    pub space: Option<Id>,
}

/// Both are `None` where the vault keeps no vector of the row.
#[derive(Debug, Serialize)]
pub struct RowVector<'a> {
    pub n: u32,
    pub vector: Option<&'a [f32]>,
    pub space: Option<Id>,
}

impl<'a> Vectors<'a> {
    /// Of these rows, each by its number.
    pub fn of(question: Option<&'a InSpace>, rows: &'a [(u32, Option<InSpace>)]) -> Vectors<'a> {
        let of_row = |(n, kept): &'a (u32, Option<InSpace>)| RowVector {
            n: *n,
            vector: kept.as_ref().map(|(vector, _)| vector.as_slice()),
            space: kept.as_ref().and_then(|(_, space)| *space),
        };
        let of_question = |(vector, space): &'a InSpace| QuestionVector {
            vector,
            space: *space,
        };
        Vectors {
            question: question.map(of_question),
            rows: rows.iter().map(of_row).collect(),
        }
    }
}

/// How alike the rows are, and the question and each of them: the cosines of their vectors. Two vectors that are not said
/// to lie in one space have no number.
#[derive(Debug, PartialEq, Serialize)]
pub struct Similarities {
    /// The cosine that a 1 stands for in what follows: [`UNIT`].
    pub unit: f32,
    /// The numbers of the rows that have a vector, in their order: what follows goes by their places in this list.
    pub rows: Vec<u32>,
    /// Of the question with each of `rows`. `None`: the ask has no vector.
    pub question: Option<Vec<Option<i16>>>,
    /// The upper triangle: `pairs[a][b - a - 1]` is of `rows[a]` and `rows[b]`, for every `a` before `b`.
    pub pairs: Vec<Vec<Option<i16>>>,
    /// The numbers of the rows that have no vector, and so no number above.
    pub without_vector: Vec<u32>,
}

impl Similarities {
    /// Of these rows, each by its number.
    pub fn of(question: Option<&InSpace>, rows: &[(u32, Option<InSpace>)]) -> Similarities {
        let (mut with_vector, mut without_vector) = (Vec::new(), Vec::new());
        let mut held: Vec<Measured> = Vec::new();
        for (n, kept) in rows {
            if let Some(vector) = kept {
                with_vector.push(*n);
                held.push(Measured::of(vector));
            } else {
                without_vector.push(*n);
            }
        }
        let with_each = |one: &Measured, others: &[Measured]| -> Vec<Option<i16>> {
            others.iter().map(|other| one.cosine(other)).collect()
        };
        let pairs = (1..).zip(&held);
        Similarities {
            unit: UNIT,
            rows: with_vector,
            question: question.map(|question| with_each(&Measured::of(question), &held)),
            pairs: pairs
                .map(|(next, row)| with_each(row, &held[next..]))
                .collect(),
            without_vector,
        }
    }
}

/// How one row is linked to the others the program is shown. Of a link to any other row nothing is said.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Links {
    pub n: u32,
    /// What a claim is about, as a number of this input alone, from 0: equal numbers, one subject. `None`: the row is no
    /// claim, or the asker is not given what it is about.
    pub subject: Option<u32>,
    /// The number of the claim it superseded.
    pub supersedes: Option<u32>,
    /// The numbers of the rows it was written from.
    pub written_from: Vec<u32>,
}

/// A cosine is told as a whole number of these: shorter than its decimals, and read sooner by a program's runtime.
const UNIT: f32 = 0.0001;

/// A vector whose length is reckoned once, for all its cosines.
struct Measured<'a> {
    vector: &'a [f32],
    space: Option<Id>,
    /// What brings the vector to length 1; 0 where it points nowhere.
    to_length_1: f32,
}

impl Measured<'_> {
    fn of((vector, space): &InSpace) -> Measured<'_> {
        let length = product(vector, vector).sqrt();
        let to_length_1 = if length.is_normal() {
            length.recip()
        } else {
            0.0
        };
        Measured {
            vector,
            space: *space,
            to_length_1,
        }
    }

    /// The cosine of the two in [`UNIT`]s, as the core reckons it: 0 for two of different widths. `None`: they are not
    /// said to lie in one space.
    fn cosine(&self, other: &Measured) -> Option<i16> {
        if self.space.is_none() || self.space != other.space {
            return None;
        }
        let cosine = if self.vector.len() == other.vector.len() {
            product(self.vector, other.vector) * self.to_length_1 * other.to_length_1
        } else {
            0.0
        };
        Some((cosine.clamp(-1.0, 1.0) / UNIT).round() as i16)
    }
}

/// The sum of the products of two vectors' parts, sixteen at a time, so that the machine adds up several at once.
fn product(one: &[f32], other: &[f32]) -> f32 {
    let (ones, ones_rest) = one.as_chunks::<16>();
    let (others, others_rest) = other.as_chunks::<16>();
    let mut sums = [0.0_f32; 16];
    for (one, other) in ones.iter().zip(others) {
        for ((sum, one), other) in sums.iter_mut().zip(one).zip(other) {
            *sum += one * other;
        }
    }
    let rest = ones_rest.iter().zip(others_rest);
    let rest = rest.map(|(one, other)| one * other).sum::<f32>();
    sums.iter().sum::<f32>() + rest
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::Purpose;

    /// Two vectors of two spaces say nothing of each other, and neither does one of which nobody says the space.
    #[test]
    fn two_vectors_have_a_number_only_where_they_lie_in_one_space() {
        let space = |name: &str| {
            let purpose = Purpose::new("recall.shown_more_test");
            Some(Id::of(purpose, &[name.as_bytes()]))
        };
        let (here, there) = (space("here"), space("there"));
        let rows = [
            (0, Some((vec![1.0, 0.0], here))),
            (1, Some((vec![3.0, 4.0], here))),
            (2, None),
            (3, Some((vec![1.0, 0.0], there))),
        ];
        let alike = |space| Similarities::of(Some(&(vec![0.0, 2.0], space)), &rows);
        let told = Similarities {
            unit: 0.0001,
            rows: vec![0, 1, 3],
            question: Some(vec![Some(0), Some(8_000), None]),
            pairs: vec![vec![Some(6_000), None], vec![None], vec![]],
            without_vector: vec![2],
        };
        assert_eq!(alike(here), told);
        assert_eq!(alike(None).question, Some(vec![None; 3]));
    }
}
