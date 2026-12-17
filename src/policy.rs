//! Lower a complete table to a checked expression. Only rewrite piecewise
//! constant functions: preserve values outside the service's input domain.
use super::{BinaryOp, Block, CheckedProgram, Expr, ExprKind, Function, Type};
use std::collections::BTreeSet;
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Number(u64),
    Flag(bool),
}

pub struct PolicyEdit {
    pub target: String,
    pub range: Range<usize>,
    pub replacement: String,
}

fn tail(block: &Block) -> Option<&Expr> {
    if block.statements.is_empty() {
        block.result.as_deref()
    } else {
        None
    }
}

// Evaluate the supported expression subset at n, collecting every possible
// change point, including those in the unselected branch.
fn evaluate(expr: &Expr, param: &str, n: u64, starts: &mut BTreeSet<u64>) -> Option<Outcome> {
    use ExprKind::*;
    match &expr.kind {
        Bool(value) => Some(Outcome::Flag(*value)),
        Number(value) => Some(Outcome::Number(*value)),
        If(test, yes, no) => {
            let Outcome::Flag(pass) = evaluate(test, param, n, starts)? else {
                return None;
            };
            let a = evaluate(tail(yes)?, param, n, starts)?;
            let b = evaluate(tail(no)?, param, n, starts)?;
            Some(if pass { a } else { b })
        }
        Binary(left, op, right) => {
            let (a, b, cut) = match (&left.kind, &right.kind) {
                (Variable(name), Number(c)) if name == param => (n, *c, *c),
                (Number(c), Variable(name)) if name == param => (*c, n, *c),
                _ => return None,
            };
            starts.insert(cut);
            starts.extend(cut.checked_add(1));
            Some(Outcome::Flag(match op {
                BinaryOp::Less => a < b,
                BinaryOp::LessEqual => a <= b,
                BinaryOp::Equal => a == b,
                _ => return None,
            }))
        }
        _ => None,
    }
}

// A balanced tree keeps generated call-independent branch depth logarithmic.
fn render(bands: &[(u64, Outcome)], param: &str, indent: usize) -> String {
    if let [(_, value)] = bands {
        return match value {
            Outcome::Flag(b) => b.to_string(),
            Outcome::Number(n) => n.to_string(),
        };
    }
    let (a, b) = bands.split_at(bands.len() / 2);
    let left = render(a, param, indent + 4);
    let right = render(b, param, indent + 4);
    let pad = " ".repeat(indent);
    format!(
        "if {param} <= {} {{\n{pad}    {left}\n{pad}}} else {{\n{pad}    {right}\n{pad}}}",
        b[0].0 - 1
    )
}

impl CheckedProgram<'_> {
    fn policy_target(&self, handler: &str) -> Result<&Function, String> {
        let mut current = handler;
        let mut seen = BTreeSet::new();
        loop {
            let signature = self
                .function_signature(current)
                .map_err(|e| e.to_string())?;
            if !seen.insert(signature.id) {
                return Err("recursive forwarding".into());
            }
            let f = &self.program.functions[signature.id.0];
            let [(param, Type::U64)] = f.params.as_slice() else {
                return Err("expected one u64 parameter".into());
            };
            if !f.public || !matches!(f.result, Type::Bool | Type::U64) {
                return Err("expected public bool or u64 policy".into());
            }
            if let Some(Expr {
                kind: ExprKind::Call(callee, args),
                ..
            }) = tail(&f.body)
            {
                if matches!(args.as_slice(),[Expr{kind:ExprKind::Variable(arg),..}] if arg==param) {
                    current = callee;
                    continue;
                }
            }
            return Ok(f);
        }
    }

    /// Inclusive ranges must partition exactly the declared input domain.
    pub fn plan_policy(
        &self,
        handler: &str,
        bounds: [u64; 2],
        mut rules: Vec<([u64; 2], Outcome)>,
    ) -> Result<PolicyEdit, String> {
        let f = self.policy_target(handler)?;
        let param = &f.params[0].0;
        let [lo, hi] = bounds;
        if lo > hi || rules.is_empty() || rules.len() > 64 {
            return Err("expected 1..64 policy ranges".into());
        }
        rules.sort_by_key(|r| r.0);
        let mut expected = Some(lo);
        let mut starts = BTreeSet::from([0]);
        for &([first, last], value) in &rules {
            if first > last || Some(first) != expected || last > hi {
                return Err("ranges must partition the domain".into());
            }
            if !matches!(
                (&f.result, value),
                (Type::Bool, Outcome::Flag(_)) | (Type::U64, Outcome::Number(_))
            ) {
                return Err("output type mismatch".into());
            }
            starts.insert(first);
            expected = last.checked_add(1);
        }
        if expected != hi.checked_add(1) {
            return Err("incomplete domain".into());
        }
        starts.extend(expected);
        let unsupported = "expected a pure decision tree of literals and comparisons";
        let expr = tail(&f.body).ok_or(unsupported)?;
        evaluate(expr, param, 0, &mut starts).ok_or(unsupported)?;
        if starts.len() > 512 {
            return Err("existing policy is too complex".into());
        }
        let mut bands = Vec::new();
        for n in starts {
            let value = match rules.iter().find(|([a, b], _)| (*a..=*b).contains(&n)) {
                Some((_, v)) => *v,
                None => evaluate(expr, param, n, &mut BTreeSet::new()).ok_or(unsupported)?,
            };
            if bands.last().is_none_or(|&(_, last)| last != value) {
                bands.push((n, value));
            }
        }
        if bands.len() > 64 {
            return Err("result exceeds 64 bands".into());
        }
        let body = render(&bands, param, 4);
        let replacement = format!("{{\n    {body}\n}}");
        let range = f.body_start..f.end;
        let mut candidate = self.source.to_owned();
        candidate.replace_range(range.clone(), &replacement);
        CheckedProgram::new(&candidate)?;
        Ok(PolicyEdit {
            target: f.name.clone(),
            range,
            replacement,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserve_outside_values_and_extreme_points() {
        let text="fn rate(n:u64) -> u64 { if n == 0 { 4 } else { if 18446744073709551615 <= n { 9 } else { 1 } } } fn main() {}";
        let original = CheckedProgram::new(text).unwrap();
        let edit = original
            .plan_policy(
                "rate",
                [2, 8],
                vec![([6, 8], Outcome::Number(12)), ([2, 5], Outcome::Number(7))],
            )
            .unwrap();
        let mut candidate = text.to_owned();
        candidate.replace_range(edit.range, &edit.replacement);
        let checked = CheckedProgram::new(&candidate).unwrap();
        let expr = tail(&checked.policy_target("rate").unwrap().body).unwrap();
        for (n, result) in [
            (0, 4),
            (1, 1),
            (2, 7),
            (5, 7),
            (6, 12),
            (8, 12),
            (9, 1),
            (u64::MAX - 1, 1),
            (u64::MAX, 9),
        ] {
            assert_eq!(
                evaluate(expr, "n", n, &mut BTreeSet::new()),
                Some(Outcome::Number(result))
            );
        }
    }

    #[test]
    fn refuse_arithmetic_cycles_gaps_and_overlap() {
        let p=CheckedProgram::new("fn inc(n:u64)->u64 { n+1 } fn recurse(n:u64)->u64 { recurse(n) } fn rate(n:u64)->u64 { 2 } fn main() {}").unwrap();
        let a = Outcome::Number(1);
        for fun in ["inc", "recurse"] {
            assert!(p.plan_policy(fun, [0, 9], vec![([0, 9], a)]).is_err());
        }
        for ranges in [
            vec![([0, 3], a), ([5, 9], a)],
            vec![([0, 5], a), ([5, 9], a)],
            vec![([0, 9], Outcome::Flag(false))],
        ] {
            assert!(p.plan_policy("rate", [0, 9], ranges).is_err());
        }
    }
}
