//! Read-only change queries over a checked program, independent of file layout.
use super::{CheckedProgram, FunctionId};
use std::collections::BTreeSet;
use std::ops::Range;

pub struct ChangeContext<'a> {
    pub definition: Range<usize>,
    pub callers: Vec<&'a str>,
    pub dependencies: Vec<&'a str>,
    /// Includes the target and every function which may reach it.
    pub impacted: BTreeSet<&'a str>,
}

impl CheckedProgram<'_> {
    /// Project convention. Validate even malformed verify_ declarations so
    /// signature edits cannot silently turn a test into a skipped check.
    pub fn verification_roots(&self) -> Result<Vec<&str>, String> {
        let names = self
            .program
            .functions
            .iter()
            .filter(|f| f.name.starts_with("verify_"))
            .map(|f| f.name.as_str())
            .collect::<Vec<_>>();
        if !names.is_empty() {
            self.test_roots(&names)?;
        }
        Ok(names)
    }

    pub(super) fn impact(&self, changed: FunctionId) -> Vec<bool> {
        let mut pending = vec![changed];
        let mut affected = vec![false; self.program.functions.len()];
        while let Some(id) = pending.pop() {
            if !affected[id.0] {
                affected[id.0] = true;
                pending.extend(self.references(id).map(|call| call.caller));
            }
        }
        affected
    }

    pub fn change_context(&self, name: &str) -> Result<ChangeContext<'_>, String> {
        let id = FunctionId(self.inspect_function(name).map_err(|e| e.to_string())?.id);
        let functions = &self.program.functions;
        let target = &functions[id.0];
        let callers = self
            .references(id)
            .map(|site| site.caller)
            .collect::<BTreeSet<_>>();
        let dependencies = self
            .semantics
            .references
            .iter()
            .filter(|(_, sites)| sites.iter().any(|site| site.caller == id))
            .map(|(callee, _)| functions[callee.0].name.as_str())
            .collect();
        let impacted = functions
            .iter()
            .zip(self.impact(id))
            .filter_map(|(f, yes)| yes.then_some(f.name.as_str()))
            .collect();
        Ok(ChangeContext {
            definition: target.start..target.end,
            callers: callers
                .into_iter()
                .map(|f| functions[f.0].name.as_str())
                .collect(),
            dependencies,
            impacted,
        })
    }
}
