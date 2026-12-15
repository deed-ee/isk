use super::{check_source, declarations, parse, CheckedProgram, Diagnostic};
use std::ops::Range;

pub struct Repair {
    pub range: Range<usize>,
    pub replacement: String,
}

#[derive(Default)]
pub struct Diagnosis {
    pub errors: Vec<Diagnostic>,
    /// A single joint edit set; no subset is independently validated.
    pub repairs: Vec<Repair>,
}

// ISK names are ASCII. Accept one insertion, deletion, substitution or
// adjacent transposition; ties are deliberately not broken.
fn nearby(a: &[u8], b: &[u8]) -> bool {
    if a.len() > b.len() {
        return nearby(b, a);
    }
    let shared = a.iter().zip(b).take_while(|(a, b)| a == b).count();
    let (a, b) = (&a[shared..], &b[shared..]);
    match b.len() - a.len() {
        1 => a == &b[1..],
        0 if !a.is_empty() => {
            a[1..] == b[1..] || (a.len() >= 2 && a[0] == b[1] && a[1] == b[0] && a[2..] == b[2..])
        }
        _ => false,
    }
}

pub(super) fn suggest<'a>(
    start: usize,
    name: &str,
    names: impl Iterator<Item = &'a String>,
) -> Option<Repair> {
    let mut candidates = names.filter(|s| nearby(name.as_bytes(), s.as_bytes()));
    let replacement = candidates.next()?.clone();
    candidates.next().is_none().then_some(Repair {
        range: start..start + name.len(),
        replacement,
    })
}

pub fn diagnose(source: &str) -> Diagnosis {
    let mut result = Diagnosis::default();
    let setup = parse(source).and_then(|program| Ok((declarations(&program)?, program)));
    let (mut checker, program) = match setup {
        Ok(pair) => pair,
        Err(e) => {
            result.errors.push(e);
            return result;
        }
    };
    for (index, function) in program.functions.iter().enumerate() {
        if let Err(error) = checker.function(index, function) {
            result.errors.push(error);
            result.repairs.extend(checker.suggestion.take());
        }
    }
    if !result.repairs.is_empty() {
        let mut candidate = source.to_owned();
        for edit in result.repairs.iter().rev() {
            candidate.replace_range(edit.range.clone(), &edit.replacement);
        }
        if result.repairs.len() != result.errors.len() || check_source(&candidate).is_err() {
            result.repairs.clear();
        }
    }
    result
}

impl CheckedProgram<'_> {
    /// Stable within a fixed declaration layout. Hash only bodies reachable
    /// from this root, but include every interface for conservative invalidation.
    pub fn test_fingerprint(&self, name: &str) -> Result<String, String> {
        use sha2::{Digest, Sha256};
        let mut pending = vec![self.function_signature(name).map_err(|e| e.to_string())?.id];
        let mut reachable = vec![false; self.program.functions.len()];
        let mut calls = vec![Vec::new(); reachable.len()];
        for (callee, refs) in &self.semantics.references {
            for site in refs {
                calls[site.caller.0].push(*callee);
            }
        }
        while let Some(id) = pending.pop() {
            if !reachable[id.0] {
                reachable[id.0] = true;
                pending.extend(&calls[id.0]);
            }
        }
        let mut hash = Sha256::new();
        let mut add = |value: &str| {
            hash.update(value.len().to_le_bytes());
            hash.update(value.as_bytes());
        };
        add(name);
        add(&format!("{:?}", self.program.records));
        for (index, f) in self.program.functions.iter().enumerate() {
            add(&f.name);
            add(if f.public { "public" } else { "private" });
            add(&self.source[f.start..if reachable[index] {
                f.end
            } else {
                f.body_start
            }]);
        }
        Ok(format!("{:x}", hash.finalize()))
    }
}
