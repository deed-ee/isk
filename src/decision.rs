//! Finite decision tables over checked scalar domains. No code execution.
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub type Fields = BTreeMap<String, Value>;

pub enum Domain {
    Integer(u64, u64),
    Boolean,
    Choices(Vec<String>),
}

pub struct Probe {
    pub input: Fields,
    /// Zero-based row indices. Exactly one match is required for a partition.
    pub matches: Vec<usize>,
}

pub fn interval(value: &Value) -> Option<(u64, u64)> {
    if let Some(n) = value.as_u64() {
        return Some((n, n));
    }
    let [lo, hi] = value.as_array()?.as_slice() else {
        return None;
    };
    Some((lo.as_u64()?, hi.as_u64()?))
}

fn samples(domain: &Domain, predicates: &[&Value]) -> Option<Vec<Value>> {
    let values = match domain {
        Domain::Integer(min, max) => {
            if min > max {
                return None;
            }
            let mut points = BTreeSet::from([*min, *max]);
            for predicate in predicates {
                let (lo, hi) = interval(predicate)?;
                if lo < *min || hi > *max || lo > hi {
                    return None;
                }
                points.extend([lo, hi]);
                if lo > *min {
                    points.insert(lo - 1);
                }
                if hi < *max {
                    points.insert(hi + 1);
                }
            }
            return Some(points.into_iter().map(Value::from).collect());
        }
        Domain::Boolean => vec![Value::Bool(false), Value::Bool(true)],
        Domain::Choices(names) => {
            if names.is_empty() || names.iter().collect::<BTreeSet<_>>().len() != names.len() {
                return None;
            }
            names.iter().cloned().map(Value::String).collect()
        }
    };
    predicates
        .iter()
        .all(|v| values.contains(v))
        .then_some(values)
}

/// Missing predicates are wildcards. Sample both ends of each atomic interval.
pub fn plan(domains: &BTreeMap<String, Domain>, rows: &[&Fields]) -> Result<Vec<Probe>, String> {
    if !(1..=256).contains(&rows.len()) {
        return Err("expected 1..256 rules".into());
    }
    for (index, row) in rows.iter().enumerate() {
        for field in row.keys() {
            if !domains.contains_key(field) {
                return Err(format!("rule {index}: unknown input `{field}`"));
            }
        }
    }
    let mut inputs = vec![Fields::new()];
    for (name, domain) in domains {
        let predicates = rows
            .iter()
            .filter_map(|row| row.get(name))
            .collect::<Vec<_>>();
        let values = samples(domain, &predicates)
            .ok_or_else(|| format!("invalid domain or condition for `{name}`"))?;
        if values.len() > 256 / inputs.len() {
            return Err("decision table exceeds 256 probes".into());
        }
        let mut expanded = Vec::new();
        for input in inputs {
            for value in &values {
                let mut next = input.clone();
                next.insert(name.clone(), value.clone());
                expanded.push(next);
            }
        }
        inputs = expanded;
    }
    Ok(inputs
        .into_iter()
        .map(|input| {
            let matches = rows
                .iter()
                .enumerate()
                .filter_map(|(i, row)| {
                    row.iter()
                        .all(|(name, condition)| {
                            let value = &input[name];
                            match (value.as_u64(), interval(condition)) {
                                (Some(n), Some((lo, hi))) => (lo..=hi).contains(&n),
                                _ => value == condition,
                            }
                        })
                        .then_some(i)
                })
                .collect();
            Probe { input, matches }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn adjacent_extremes_and_finite_choices() {
        let domains = BTreeMap::from([
            ("n".into(), Domain::Integer(0, u64::MAX)),
            (
                "tier".into(),
                Domain::Choices(vec!["普通".into(), "rush".into()]),
            ),
        ]);
        let first = Fields::from([("n".into(), json!([0, u64::MAX - 1]))]);
        let last = Fields::from([
            ("n".into(), json!(u64::MAX)),
            ("tier".into(), json!("普通")),
        ]);
        let probes = plan(&domains, &[&first, &last]).unwrap();
        let gaps: Vec<_> = probes.iter().filter(|p| p.matches.is_empty()).collect();
        assert_eq!(gaps.len(), 1);
        assert_eq!(gaps[0].input["n"], u64::MAX);
        assert_eq!(gaps[0].input["tier"], "rush");
        for invalid in [json!({"n": [5,4]}), json!({"tier":"bad"}), json!({"x":1})] {
            let row = serde_json::from_value(invalid).unwrap();
            assert!(plan(&domains, &[&row]).is_err());
        }
    }

    #[test]
    fn oversized_cartesian_product_is_not_truncated() {
        let domains = (0..9).map(|i| (i.to_string(), Domain::Boolean)).collect();
        assert!(plan(&domains, &[&Fields::new()]).is_err());
    }
}
